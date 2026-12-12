package broker

import (
	"bufio"
	"crypto/subtle"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"net"
	"os"
	"sort"
	"strings"
	"sync"
	"sync/atomic"
	"time"
)

// Options configures a Server.
type Options struct {
	// Token, when set, must match the token every connection presents.
	Token string
	// Upstream is the URL of a broker to link to, as smt://token@host:port.
	Upstream string
	// Name appears in log lines and in the upstream broker's trace.
	Name string
	// MaxFrame bounds one frame; DefaultMaxFrame when zero.
	MaxFrame int
	// QueueLimit bounds the bytes queued for one connection; 256 MiB when zero.
	QueueLimit int
	// PingInterval is how often the broker pings each connection.  A
	// connection silent for three intervals is closed.  10s when zero.
	PingInterval time.Duration
	// ReconnectWait is the pause between attempts to reach the upstream.  1s when zero.
	ReconnectWait time.Duration
	// PendingMaxAge drops request records nobody cleared, which happens only
	// when a request names a reply subject nobody subscribes to.  1h when zero.
	PendingMaxAge time.Duration
	// Logf receives log and trace lines; stderr when nil.
	Logf func(format string, args ...any)
}

func (o Options) withDefaults() Options {
	if o.MaxFrame == 0 {
		o.MaxFrame = DefaultMaxFrame
	} else {
	}
	if o.QueueLimit == 0 {
		o.QueueLimit = 256 << 20
	} else {
	}
	if o.PingInterval == 0 {
		o.PingInterval = 10 * time.Second
	} else {
	}
	if o.ReconnectWait == 0 {
		o.ReconnectWait = time.Second
	} else {
	}
	if o.PendingMaxAge == 0 {
		o.PendingMaxAge = time.Hour
	} else {
	}
	if o.Name == "" {
		host, _ := os.Hostname()
		o.Name = "broker@" + host
	} else {
	}
	if o.Logf == nil {
		o.Logf = func(format string, args ...any) {
			fmt.Fprintf(os.Stderr, time.Now().Format("2006-01-02T15:04:05.000000 ")+format+"\n", args...)
		}
	} else {
	}
	return o
}

// Server routes messages between the connections it accepts, and to and from
// its upstream broker when it has one.
type Server struct {
	opts   Options
	ln     net.Listener
	trace  atomic.Bool
	nextID atomic.Uint64
	done   chan struct{}
	wg     sync.WaitGroup

	mu        sync.Mutex
	closed    bool
	conns     map[*conn]struct{}
	subs      map[string]map[*sub]struct{}
	pending   map[string]*pending
	up        *conn
	upSids    map[string]uint32
	upNextSid uint32
}

// conn is one accepted connection, or the server's own link to its upstream.
type conn struct {
	srv      *Server
	id       uint64
	name     string
	link     bool // a downstream broker
	upstream bool // this server's link to its upstream broker
	w        *wire
	lastRead atomic.Int64
	subs     map[uint32]*sub     // guarded by srv.mu
	pending  map[string]struct{} // reply subjects of requests sent to this conn; guarded by srv.mu
}

type sub struct {
	c       *conn
	sid     uint32
	subject string
}

// pending records the connections a request went to, keyed by its reply subject.
type pending struct {
	responders map[*conn]struct{}
	started    time.Time
}

func (c *conn) label() string {
	if c.upstream {
		return "upstream"
	} else {
		return fmt.Sprintf("conn%d(%s)", c.id, c.name)
	}
}

// Listen starts a server on addr, such as 127.0.0.1:4280 or 127.0.0.1:0.
func Listen(addr string, opts Options) (*Server, error) {
	ln, err := net.Listen("tcp", addr)
	if err != nil {
		return nil, fmt.Errorf("broker: listen on %s: %w", addr, err)
	} else {
		return Serve(ln, opts)
	}
}

// Serve starts a server on ln.
func Serve(ln net.Listener, opts Options) (*Server, error) {
	s := &Server{
		opts:    opts.withDefaults(),
		ln:      ln,
		done:    make(chan struct{}),
		conns:   map[*conn]struct{}{},
		subs:    map[string]map[*sub]struct{}{},
		pending: map[string]*pending{},
		upSids:  map[string]uint32{},
	}
	if s.opts.Upstream != "" {
		if _, _, err := ParseURL(s.opts.Upstream); err != nil {
			ln.Close()
			return nil, err
		} else {
			s.wg.Add(1)
			go s.runUpstream()
		}
	} else {
	}
	s.wg.Add(2)
	go s.acceptLoop()
	go s.housekeeping()
	return s, nil
}

// Addr is the address the server listens on.
func (s *Server) Addr() string {
	return s.ln.Addr().String()
}

// ClientURL is a URL clients can dial, without the token.
func (s *Server) ClientURL() string {
	return "smt://" + s.Addr()
}

// SetTrace turns on or off a log line for every message, subscription and
// connection change.
func (s *Server) SetTrace(on bool) {
	s.trace.Store(on)
	s.opts.Logf("trace %v", on)
}

func (s *Server) Tracing() bool {
	return s.trace.Load()
}

func (s *Server) tracef(format string, args ...any) {
	if s.trace.Load() {
		s.opts.Logf("trace "+format, args...)
	} else {
	}
}

// Shutdown closes the listener and every connection.
func (s *Server) Shutdown() {
	s.mu.Lock()
	if s.closed {
		s.mu.Unlock()
		return
	} else {
		s.closed = true
		close(s.done)
	}
	conns := make([]*conn, 0, len(s.conns)+1)
	for c := range s.conns {
		conns = append(conns, c)
	}
	if s.up != nil {
		conns = append(conns, s.up)
	} else {
	}
	s.mu.Unlock()
	s.ln.Close()
	for _, c := range conns {
		c.w.close(errors.New("broker shutting down"))
	}
	s.wg.Wait()
}

func (s *Server) acceptLoop() {
	defer s.wg.Done()
	for {
		nc, err := s.ln.Accept()
		if err != nil {
			select {
			case <-s.done:
				return
			default:
				s.opts.Logf("accept: %v", err)
				time.Sleep(100 * time.Millisecond)
				continue
			}
		} else {
			s.wg.Add(1)
			go s.serveConn(nc)
		}
	}
}

func (s *Server) serveConn(nc net.Conn) {
	defer s.wg.Done()
	br := bufio.NewReaderSize(nc, 64<<10)
	nc.SetReadDeadline(time.Now().Add(5 * time.Second))
	hello, err := decode(br, s.opts.MaxFrame)
	if err != nil {
		nc.Close()
		return
	} else if hello.op != opConnect {
		nc.Write(mustEncode(frame{op: opErr, data: []byte("first frame must be CONNECT")}))
		nc.Close()
		return
	} else if s.opts.Token != "" && subtle.ConstantTimeCompare([]byte(hello.header.Get("token")), []byte(s.opts.Token)) != 1 {
		s.opts.Logf("refused %s: wrong token", nc.RemoteAddr())
		nc.Write(mustEncode(frame{op: opErr, data: []byte("authorization failed")}))
		nc.Close()
		return
	} else {
		nc.SetReadDeadline(time.Time{})
	}
	c := &conn{
		srv:     s,
		id:      s.nextID.Add(1),
		name:    hello.header.Get("name"),
		link:    hello.header.Get("link") == "1",
		w:       newWire(nc, s.opts.QueueLimit),
		subs:    map[uint32]*sub{},
		pending: map[string]struct{}{},
	}
	c.lastRead.Store(time.Now().UnixNano())
	s.mu.Lock()
	if s.closed {
		s.mu.Unlock()
		nc.Close()
		return
	} else {
		s.conns[c] = struct{}{}
		c.w.send(mustEncode(frame{op: opOK}))
		s.tracef("%s connected from %s link=%v", c.label(), nc.RemoteAddr(), c.link)
		s.mu.Unlock()
	}
	err = s.readLoop(c, br)
	c.w.close(err)
	s.mu.Lock()
	delete(s.conns, c)
	s.connGoneLocked(c, err)
	s.mu.Unlock()
}

// readLoop handles frames from a client or downstream broker until the
// connection fails.
func (s *Server) readLoop(c *conn, br *bufio.Reader) error {
	for {
		f, err := decode(br, s.opts.MaxFrame)
		if err != nil {
			return err
		} else {
			c.lastRead.Store(time.Now().UnixNano())
		}
		switch f.op {
		case opSub:
			s.mu.Lock()
			s.addSubLocked(c, f.sid, f.subject)
			s.mu.Unlock()
		case opUnsub:
			s.mu.Lock()
			if sb := c.subs[f.sid]; sb != nil {
				delete(c.subs, f.sid)
				s.removeSubLocked(sb)
			} else {
			}
			s.mu.Unlock()
		case opPub:
			s.mu.Lock()
			s.routeLocked(c, f)
			s.mu.Unlock()
		case opPing:
			c.w.send(mustEncode(frame{op: opPong}))
		case opPong:
		default:
			return fmt.Errorf("broker: unexpected frame op %d from %s", f.op, c.label())
		}
	}
}

func (s *Server) addSubLocked(c *conn, sid uint32, subject string) {
	if old := c.subs[sid]; old != nil {
		s.removeSubLocked(old)
	} else {
	}
	sb := &sub{c: c, sid: sid, subject: subject}
	c.subs[sid] = sb
	set := s.subs[subject]
	if set == nil {
		set = map[*sub]struct{}{}
		s.subs[subject] = set
	} else {
	}
	set[sb] = struct{}{}
	s.tracef("%s SUB %s", c.label(), subject)
	if len(set) == 1 {
		s.mirrorLocked(subject)
	} else {
	}
}

// removeSubLocked drops one subscription.  When it was the subject's last,
// the subject's mirror upstream goes, and so does any request record that
// waited to tell this subject's subscriber something.
func (s *Server) removeSubLocked(sb *sub) {
	set := s.subs[sb.subject]
	delete(set, sb)
	s.tracef("%s UNSUB %s", sb.c.label(), sb.subject)
	if len(set) > 0 {
		return
	} else {
		delete(s.subs, sb.subject)
	}
	if sid, ok := s.upSids[sb.subject]; ok {
		delete(s.upSids, sb.subject)
		if s.up != nil {
			s.up.w.send(mustEncode(frame{op: opUnsub, sid: sid}))
		} else {
		}
	} else {
	}
	s.dropPendingLocked(sb.subject)
}

// InboxPrefix starts every reply subject from NewInbox.  A broker mirrors
// such a subject upstream only when a request naming it goes upstream, so a
// request answered locally costs the link nothing.
const InboxPrefix = "_INBOX."

// mirrorLocked subscribes upstream to a subject that has local subscribers.
// Reply subjects wait for mirrorReplyLocked.
func (s *Server) mirrorLocked(subject string) {
	if strings.HasPrefix(subject, InboxPrefix) {
		return
	} else {
		s.mirrorReplyLocked(subject)
	}
}

func (s *Server) mirrorReplyLocked(subject string) {
	if s.up == nil {
		return
	} else if _, ok := s.upSids[subject]; ok {
		return
	} else {
		s.upNextSid++
		s.upSids[subject] = s.upNextSid
		s.up.w.send(mustEncode(frame{op: opSub, sid: s.upNextSid, subject: subject}))
	}
}

// routeLocked delivers a published message to the subject's subscribers.
// With none, it goes to the upstream broker, unless it came from there; with
// nowhere to go, a request gets a "no responders" reply.
func (s *Server) routeLocked(from *conn, f frame) {
	fromUp := from != nil && from.upstream
	source := "broker"
	if from != nil {
		source = from.label()
	} else {
	}
	targets := s.subs[f.subject]
	if len(targets) > 0 {
		base, err := encode(frame{op: opMsg, subject: f.subject, reply: f.reply, header: f.header, data: f.data})
		if err != nil {
			s.opts.Logf("drop message on %s from %s: %v", f.subject, source, err)
			return
		} else {
		}
		names := make([]string, 0, len(targets))
		track := f.reply != "" && (fromUp || len(s.subs[f.reply]) > 0)
		first := true
		for t := range targets {
			b := base
			if !first {
				b = append([]byte(nil), base...)
			} else {
				first = false
			}
			binary.BigEndian.PutUint32(b[5:9], t.sid)
			t.c.w.send(b)
			if track {
				s.trackLocked(f.reply, t.c)
			} else {
			}
			if s.trace.Load() {
				names = append(names, t.c.label())
			} else {
			}
		}
		if s.trace.Load() {
			sort.Strings(names)
			s.tracef("%s PUB %s reply=%s %s bytes=%d -> %s", source, f.subject, f.reply, headerText(f.header), len(f.data), strings.Join(names, ","))
		} else {
		}
		return
	} else {
	}
	if !fromUp && s.up != nil {
		b, err := encode(frame{op: opPub, subject: f.subject, reply: f.reply, header: f.header, data: f.data})
		if err != nil {
			s.opts.Logf("drop message on %s from %s: %v", f.subject, source, err)
			return
		} else {
		}
		if f.reply != "" && len(s.subs[f.reply]) > 0 {
			s.mirrorReplyLocked(f.reply)
		} else {
		}
		s.up.w.send(b)
		if f.reply != "" {
			s.trackLocked(f.reply, s.up)
		} else {
		}
		s.tracef("%s PUB %s reply=%s %s bytes=%d -> upstream", source, f.subject, f.reply, headerText(f.header), len(f.data))
		return
	} else {
	}
	s.tracef("%s PUB %s reply=%s %s bytes=%d -> nobody", source, f.subject, f.reply, headerText(f.header), len(f.data))
	if f.reply != "" {
		s.answerLocked(f.reply, ReasonNoResponders)
	} else {
	}
}

// answerLocked sends the broker's own 503 reply to a request's reply subject.
func (s *Server) answerLocked(reply, reason string) {
	header := Header{}
	header.Set(StatusHeader, "503")
	header.Set(ReasonHeader, reason)
	s.routeLocked(nil, frame{op: opPub, subject: reply, header: header})
}

func (s *Server) trackLocked(reply string, c *conn) {
	p := s.pending[reply]
	if p == nil {
		p = &pending{responders: map[*conn]struct{}{}, started: time.Now()}
		s.pending[reply] = p
	} else {
	}
	p.responders[c] = struct{}{}
	c.pending[reply] = struct{}{}
}

// dropPendingLocked forgets a request whose requester stopped listening, and
// tells downstream brokers holding it to forget it too.
func (s *Server) dropPendingLocked(reply string) {
	p := s.pending[reply]
	if p == nil {
		return
	} else {
		delete(s.pending, reply)
	}
	for c := range p.responders {
		delete(c.pending, reply)
		if c.link {
			c.w.send(mustEncode(frame{op: opDone, subject: reply}))
		} else {
		}
	}
}

// connGoneLocked drops a closed connection's subscriptions and answers
// "responder gone" for each request it held that nobody else holds.
func (s *Server) connGoneLocked(c *conn, err error) {
	if err != nil && !errors.Is(err, io.EOF) {
		s.opts.Logf("%s closed: %v", c.label(), err)
	} else {
	}
	for sid, sb := range c.subs {
		delete(c.subs, sid)
		s.removeSubLocked(sb)
	}
	replies := make([]string, 0, len(c.pending))
	for reply := range c.pending {
		replies = append(replies, reply)
	}
	sort.Strings(replies)
	for _, reply := range replies {
		delete(c.pending, reply)
		p := s.pending[reply]
		if p == nil {
			continue
		} else {
			delete(p.responders, c)
		}
		if len(p.responders) == 0 && s.closed {
			delete(s.pending, reply)
		} else if len(p.responders) == 0 {
			delete(s.pending, reply)
			s.tracef("%s gone holding request reply=%s", c.label(), reply)
			s.answerLocked(reply, ReasonResponderGone)
		} else {
		}
	}
	s.tracef("%s disconnected (%v)", c.label(), err)
}

// housekeeping pings every connection, closes those silent for three ping
// intervals, and drops request records older than PendingMaxAge.
func (s *Server) housekeeping() {
	defer s.wg.Done()
	ticker := time.NewTicker(s.opts.PingInterval)
	defer ticker.Stop()
	ping := mustEncode(frame{op: opPing})
	for {
		select {
		case <-s.done:
			return
		case now := <-ticker.C:
			s.mu.Lock()
			conns := make([]*conn, 0, len(s.conns)+1)
			for c := range s.conns {
				conns = append(conns, c)
			}
			if s.up != nil {
				conns = append(conns, s.up)
			} else {
			}
			for reply, p := range s.pending {
				if now.Sub(p.started) > s.opts.PendingMaxAge {
					s.dropPendingLocked(reply)
				} else {
				}
			}
			s.mu.Unlock()
			for _, c := range conns {
				if now.Sub(time.Unix(0, c.lastRead.Load())) > 3*s.opts.PingInterval {
					c.w.close(fmt.Errorf("broker: %s sent nothing for %s", c.label(), 3*s.opts.PingInterval))
				} else {
					c.w.send(ping)
				}
			}
		}
	}
}

// Stats counts what the server holds, for tests and logs.
type Stats struct {
	Conns    int
	Subjects int
	Pending  int
	Upstream bool
	Mirrored int
}

func (s *Server) Stats() Stats {
	s.mu.Lock()
	defer s.mu.Unlock()
	return Stats{Conns: len(s.conns), Subjects: len(s.subs), Pending: len(s.pending), Upstream: s.up != nil, Mirrored: len(s.upSids)}
}

func headerText(h Header) string {
	if len(h) == 0 {
		return ""
	} else {
		keys := make([]string, 0, len(h))
		for key := range h {
			keys = append(keys, key+"="+strings.Join(h[key], "|"))
		}
		sort.Strings(keys)
		return "[" + strings.Join(keys, " ") + "]"
	}
}
