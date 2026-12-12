package broker

import (
	"bufio"
	"crypto/rand"
	"encoding/hex"
	"fmt"
	"net"
	"os"
	"sync"
	"sync/atomic"
	"time"
)

// ClientOptions configures a Conn.
type ClientOptions struct {
	// Name appears in the broker's trace.
	Name string
	// Token overrides the token in the URL.
	Token string
	// DialTimeout bounds one connection attempt; 2s when zero.
	DialTimeout time.Duration
	// ReconnectWait is the pause between reconnection attempts; 1s when zero.
	ReconnectWait time.Duration
	// PingInterval is how often the client pings the broker.  A broker
	// silent for three intervals counts as gone.  10s when zero.
	PingInterval time.Duration
	// MaxFrame bounds one frame from the broker; DefaultMaxFrame when zero.
	MaxFrame int
	// QueueLimit bounds the bytes queued for the broker; 256 MiB when zero.
	QueueLimit int
	// Logf receives connection changes; stderr when nil.
	Logf func(format string, args ...any)
}

// Conn is a client connection to a broker.  It reconnects by itself and
// subscribes again to everything Subscribe registered.  Subscriptions made
// with SubscribeSync, and so requests, end with ErrDisconnected when the
// connection drops, since the broker has forgotten them.
type Conn struct {
	addr  string
	token string
	opts  ClientOptions
	done  chan struct{}

	mu      sync.Mutex
	w       *wire
	closed  bool
	subs    map[uint32]*Subscription
	nextSid uint32
	flushes []chan error
}

// Msg is one message.
type Msg struct {
	Subject string
	Reply   string
	Header  Header
	Data    []byte
	conn    *Conn
}

// Respond publishes data to the message's reply subject.
func (m *Msg) Respond(data []byte) error {
	return m.RespondMsg(&Msg{Data: data})
}

// RespondMsg publishes r with its subject set to the message's reply subject.
func (m *Msg) RespondMsg(r *Msg) error {
	if m.conn == nil || m.Reply == "" {
		return fmt.Errorf("broker: message on %s has no reply subject", m.Subject)
	} else {
		r.Subject = m.Reply
		return m.conn.PublishMsg(r)
	}
}

// StatusError turns a reply the broker made up itself into ErrNoResponders or
// ErrResponderGone, and returns nil for any other message.
func StatusError(m *Msg) error {
	if m == nil || m.Header.Get(StatusHeader) != "503" {
		return nil
	} else if m.Header.Get(ReasonHeader) == ReasonResponderGone {
		return ErrResponderGone
	} else {
		return ErrNoResponders
	}
}

// Subscription receives messages on one subject.
type Subscription struct {
	Subject string
	conn    *Conn
	sid     uint32
	sync    bool

	mu      sync.Mutex
	ch      chan *Msg
	stopped bool
	lost    chan struct{}
	lostErr error
	dropped int
}

// Connect dials the broker at rawURL (smt://token@host:port) once.  Later
// losses of the connection are repaired in the background.
func Connect(rawURL string, opts ClientOptions) (*Conn, error) {
	addr, token, err := ParseURL(rawURL)
	if err != nil {
		return nil, err
	} else if opts.Token != "" {
		token = opts.Token
	} else {
	}
	if opts.DialTimeout == 0 {
		opts.DialTimeout = 2 * time.Second
	} else {
	}
	if opts.ReconnectWait == 0 {
		opts.ReconnectWait = time.Second
	} else {
	}
	if opts.PingInterval == 0 {
		opts.PingInterval = 10 * time.Second
	} else {
	}
	if opts.MaxFrame == 0 {
		opts.MaxFrame = DefaultMaxFrame
	} else {
	}
	if opts.QueueLimit == 0 {
		opts.QueueLimit = 256 << 20
	} else {
	}
	if opts.Logf == nil {
		opts.Logf = func(format string, args ...any) {
			fmt.Fprintf(os.Stderr, "broker client: "+format+"\n", args...)
		}
	} else {
	}
	nc, br, err := dialHandshake(addr, token, opts.Name, false, opts.DialTimeout, opts.MaxFrame)
	if err != nil {
		return nil, err
	} else {
	}
	c := &Conn{addr: addr, token: token, opts: opts, done: make(chan struct{}), subs: map[uint32]*Subscription{}}
	c.mu.Lock()
	c.attachLocked(nc, br)
	c.mu.Unlock()
	return c, nil
}

// attachLocked starts using a freshly dialled connection and subscribes
// again to every persistent subscription.
func (c *Conn) attachLocked(nc net.Conn, br *bufio.Reader) {
	w := newWire(nc, c.opts.QueueLimit)
	c.w = w
	for sid, s := range c.subs {
		w.send(mustEncode(frame{op: opSub, sid: sid, subject: s.Subject}))
	}
	var lastRead atomic.Int64
	lastRead.Store(time.Now().UnixNano())
	go c.readLoop(w, br, &lastRead)
	go c.keepalive(w, &lastRead)
}

func (c *Conn) readLoop(w *wire, br *bufio.Reader, lastRead *atomic.Int64) {
	var err error
	for err == nil {
		var f frame
		f, err = decode(br, c.opts.MaxFrame)
		if err != nil {
			break
		} else {
			lastRead.Store(time.Now().UnixNano())
		}
		switch f.op {
		case opMsg:
			c.mu.Lock()
			s := c.subs[f.sid]
			c.mu.Unlock()
			if s != nil {
				s.deliver(&Msg{Subject: f.subject, Reply: f.reply, Header: f.header, Data: f.data, conn: c})
			} else {
			}
		case opPing:
			w.send(mustEncode(frame{op: opPong}))
		case opPong:
			c.mu.Lock()
			if len(c.flushes) > 0 {
				c.flushes[0] <- nil
				c.flushes = c.flushes[1:]
			} else {
			}
			c.mu.Unlock()
		case opErr:
			err = fmt.Errorf("broker error: %s", f.data)
		default:
			err = fmt.Errorf("broker: unexpected frame op %d", f.op)
		}
	}
	w.close(err)
	c.lost(w, err)
}

// keepalive pings the broker, and closes the connection when the broker has
// sent nothing for three ping intervals.
func (c *Conn) keepalive(w *wire, lastRead *atomic.Int64) {
	ticker := time.NewTicker(c.opts.PingInterval)
	defer ticker.Stop()
	ping := mustEncode(frame{op: opPing})
	for {
		select {
		case <-w.done:
			return
		case now := <-ticker.C:
			if now.Sub(time.Unix(0, lastRead.Load())) > 3*c.opts.PingInterval {
				w.close(fmt.Errorf("broker sent nothing for %s", 3*c.opts.PingInterval))
				return
			} else {
				w.send(ping)
			}
		}
	}
}

// lost ends the connection's one-shot subscriptions and pending flushes, and
// starts reconnecting.
func (c *Conn) lost(w *wire, err error) {
	c.mu.Lock()
	if c.w != w {
		c.mu.Unlock()
		return
	} else {
		c.w = nil
	}
	for _, ch := range c.flushes {
		ch <- ErrDisconnected
	}
	c.flushes = nil
	for sid, s := range c.subs {
		if s.sync {
			delete(c.subs, sid)
			s.end(ErrDisconnected)
		} else {
		}
	}
	closed := c.closed
	c.mu.Unlock()
	if closed {
		return
	} else {
		c.opts.Logf("lost broker %s: %v; reconnecting every %s", c.addr, err, c.opts.ReconnectWait)
		go c.reconnect()
	}
}

func (c *Conn) reconnect() {
	for {
		select {
		case <-c.done:
			return
		case <-time.After(c.opts.ReconnectWait):
		}
		nc, br, err := dialHandshake(c.addr, c.token, c.opts.Name, false, c.opts.DialTimeout, c.opts.MaxFrame)
		if err != nil {
			continue
		} else {
		}
		c.mu.Lock()
		if c.closed {
			c.mu.Unlock()
			nc.Close()
			return
		} else {
			c.attachLocked(nc, br)
			count := len(c.subs)
			c.mu.Unlock()
			c.opts.Logf("reconnected to broker %s; subscribed again to %d subjects", c.addr, count)
			return
		}
	}
}

// Connected reports whether the connection is up now.
func (c *Conn) Connected() bool {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.w != nil
}

// Close ends the connection and every subscription.
func (c *Conn) Close() {
	c.mu.Lock()
	if c.closed {
		c.mu.Unlock()
		return
	} else {
		c.closed = true
		close(c.done)
	}
	w := c.w
	c.w = nil
	subs := c.subs
	c.subs = map[uint32]*Subscription{}
	for _, ch := range c.flushes {
		ch <- ErrConnectionClosed
	}
	c.flushes = nil
	c.mu.Unlock()
	for _, s := range subs {
		s.end(ErrConnectionClosed)
	}
	if w != nil {
		w.finish(2 * time.Second)
	} else {
	}
}

// send queues one frame.  A frame over the size limit is refused here: the
// broker would close the connection on reading it.
func (c *Conn) send(f frame) error {
	b, err := encode(f)
	if err != nil {
		return err
	} else if len(b)-4 > c.opts.MaxFrame {
		return fmt.Errorf("%w: %d bytes, limit %d", ErrFrameTooLarge, len(b)-4, c.opts.MaxFrame)
	} else {
	}
	c.mu.Lock()
	w := c.w
	closed := c.closed
	c.mu.Unlock()
	if closed {
		return ErrConnectionClosed
	} else if w == nil || !w.send(b) {
		return ErrDisconnected
	} else {
		return nil
	}
}

// Publish sends data to subject.
func (c *Conn) Publish(subject string, data []byte) error {
	return c.PublishMsg(&Msg{Subject: subject, Data: data})
}

// PublishRequest sends data to subject with a reply subject.
func (c *Conn) PublishRequest(subject, reply string, data []byte) error {
	return c.PublishMsg(&Msg{Subject: subject, Reply: reply, Data: data})
}

// PublishMsg sends m.
func (c *Conn) PublishMsg(m *Msg) error {
	return c.send(frame{op: opPub, subject: m.Subject, reply: m.Reply, header: m.Header, data: m.Data})
}

// Flush waits until the broker has handled everything sent before it.
func (c *Conn) Flush(timeout time.Duration) error {
	ch := make(chan error, 1)
	c.mu.Lock()
	w := c.w
	if c.closed {
		c.mu.Unlock()
		return ErrConnectionClosed
	} else if w == nil {
		c.mu.Unlock()
		return ErrDisconnected
	} else {
		c.flushes = append(c.flushes, ch)
		w.send(mustEncode(frame{op: opPing}))
		c.mu.Unlock()
	}
	select {
	case err := <-ch:
		return err
	case <-time.After(timeout):
		return ErrTimeout
	}
}

// Subscribe calls handler, one message at a time, for each message on
// subject.  The subscription outlives reconnections.
func (c *Conn) Subscribe(subject string, handler func(*Msg)) (*Subscription, error) {
	s, err := c.subscribe(subject, false, 65536)
	if err != nil {
		return nil, err
	} else {
		go func() {
			for m := range s.ch {
				handler(m)
			}
		}()
		return s, nil
	}
}

// SubscribeSync returns a subscription read with NextMsg.  It ends when the
// connection drops.
func (c *Conn) SubscribeSync(subject string) (*Subscription, error) {
	return c.subscribe(subject, true, 64)
}

func (c *Conn) subscribe(subject string, oneShot bool, depth int) (*Subscription, error) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.closed {
		return nil, ErrConnectionClosed
	} else if oneShot && c.w == nil {
		return nil, ErrDisconnected
	} else {
	}
	c.nextSid++
	s := &Subscription{Subject: subject, conn: c, sid: c.nextSid, sync: oneShot, ch: make(chan *Msg, depth), lost: make(chan struct{})}
	c.subs[s.sid] = s
	if c.w != nil {
		c.w.send(mustEncode(frame{op: opSub, sid: s.sid, subject: subject}))
	} else {
	}
	return s, nil
}

func (s *Subscription) deliver(m *Msg) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.stopped {
		return
	} else {
	}
	select {
	case s.ch <- m:
	default:
		s.dropped++
		if s.dropped == 1 || s.dropped%1000 == 0 {
			s.conn.opts.Logf("subscription %s is full; dropped %d messages", s.Subject, s.dropped)
		} else {
		}
	}
}

// end stops delivery; NextMsg then returns err once the queue is empty.
func (s *Subscription) end(err error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.stopped {
		return
	} else {
		s.stopped = true
		s.lostErr = err
		close(s.lost)
		close(s.ch)
	}
}

// Unsubscribe stops the subscription.
func (s *Subscription) Unsubscribe() error {
	c := s.conn
	c.mu.Lock()
	_, live := c.subs[s.sid]
	delete(c.subs, s.sid)
	w := c.w
	c.mu.Unlock()
	if live && w != nil {
		w.send(mustEncode(frame{op: opUnsub, sid: s.sid}))
	} else {
	}
	s.end(ErrBadSubscription)
	return nil
}

// NextMsg waits up to timeout for the subscription's next message.
func (s *Subscription) NextMsg(timeout time.Duration) (*Msg, error) {
	timer := time.NewTimer(timeout)
	defer timer.Stop()
	select {
	case m, ok := <-s.ch:
		if ok {
			return m, nil
		} else {
			s.mu.Lock()
			defer s.mu.Unlock()
			return nil, s.lostErr
		}
	case <-timer.C:
		return nil, ErrTimeout
	}
}

// Request publishes data to subject and waits for the first reply.  A
// reply the broker made up becomes ErrNoResponders or ErrResponderGone.
func (c *Conn) Request(subject string, data []byte, timeout time.Duration) (*Msg, error) {
	return c.RequestMsg(&Msg{Subject: subject, Data: data}, timeout)
}

// RequestMsg is Request for a message with headers.
func (c *Conn) RequestMsg(m *Msg, timeout time.Duration) (*Msg, error) {
	inbox := NewInbox()
	s, err := c.SubscribeSync(inbox)
	if err != nil {
		return nil, err
	} else {
		defer s.Unsubscribe()
	}
	if err := c.PublishMsg(&Msg{Subject: m.Subject, Reply: inbox, Header: m.Header, Data: m.Data}); err != nil {
		return nil, err
	} else {
	}
	reply, err := s.NextMsg(timeout)
	if err != nil {
		return nil, err
	} else if err := StatusError(reply); err != nil {
		return nil, err
	} else {
		return reply, nil
	}
}

// NewInbox returns a unique reply subject.
func NewInbox() string {
	var b [12]byte
	if _, err := rand.Read(b[:]); err != nil {
		panic(err)
	} else {
		return InboxPrefix + hex.EncodeToString(b[:])
	}
}
