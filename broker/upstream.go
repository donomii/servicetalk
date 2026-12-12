package broker

import (
	"bufio"
	"fmt"
	"net"
	"net/url"
	"strings"
	"time"
)

// ParseURL splits smt://token@host:port into the address to dial and the
// token.  A bare host:port has no token.
func ParseURL(raw string) (addr, token string, err error) {
	raw = strings.TrimSpace(raw)
	if !strings.Contains(raw, "://") {
		raw = "smt://" + raw
	} else {
	}
	u, err := url.Parse(raw)
	if err != nil {
		return "", "", fmt.Errorf("broker: parse URL: %w", err)
	} else if u.Scheme != "smt" {
		return "", "", fmt.Errorf("broker: URL scheme %q, want smt://", u.Scheme)
	} else if u.Host == "" || u.Port() == "" {
		return "", "", fmt.Errorf("broker: URL %s has no host:port", RedactURL(raw))
	} else if u.User != nil {
		return u.Host, u.User.Username(), nil
	} else {
		return u.Host, "", nil
	}
}

// RedactURL replaces any token in a broker URL with REDACTED, for logs.
func RedactURL(raw string) string {
	u, err := url.Parse(strings.TrimSpace(raw))
	if err != nil {
		return "(unparsable broker URL: " + err.Error() + ")"
	} else if u.User == nil {
		return strings.TrimSpace(raw)
	} else {
		u.User = url.User("REDACTED")
		return u.String()
	}
}

// dialHandshake connects to a broker and presents the token.
func dialHandshake(addr, token, name string, link bool, timeout time.Duration, maxFrame int) (net.Conn, *bufio.Reader, error) {
	nc, err := net.DialTimeout("tcp", addr, timeout)
	if err != nil {
		return nil, nil, err
	} else {
	}
	header := Header{}
	header.Set("token", token)
	header.Set("name", name)
	if link {
		header.Set("link", "1")
	} else {
	}
	nc.SetDeadline(time.Now().Add(timeout))
	if _, err := nc.Write(mustEncode(frame{op: opConnect, header: header})); err != nil {
		nc.Close()
		return nil, nil, err
	} else {
	}
	br := bufio.NewReaderSize(nc, 64<<10)
	answer, err := decode(br, maxFrame)
	if err != nil {
		nc.Close()
		return nil, nil, fmt.Errorf("broker at %s did not answer CONNECT: %w", addr, err)
	} else if answer.op == opErr {
		nc.Close()
		return nil, nil, fmt.Errorf("broker at %s refused the connection: %s", addr, answer.data)
	} else if answer.op != opOK {
		nc.Close()
		return nil, nil, fmt.Errorf("broker at %s answered CONNECT with op %d", addr, answer.op)
	} else {
		nc.SetDeadline(time.Time{})
		return nc, br, nil
	}
}

// runUpstream keeps the link to the upstream broker up.
func (s *Server) runUpstream() {
	defer s.wg.Done()
	addr, token, _ := ParseURL(s.opts.Upstream)
	failures := 0
	for {
		select {
		case <-s.done:
			return
		default:
		}
		nc, br, err := dialHandshake(addr, token, s.opts.Name, true, 5*time.Second, s.opts.MaxFrame)
		if err != nil {
			if failures == 0 {
				s.opts.Logf("upstream %s unreachable: %v; retrying every %s", RedactURL(s.opts.Upstream), err, s.opts.ReconnectWait)
			} else {
			}
			failures++
			select {
			case <-s.done:
				return
			case <-time.After(s.opts.ReconnectWait):
				continue
			}
		} else {
			failures = 0
		}
		c := &conn{srv: s, upstream: true, w: newWire(nc, s.opts.QueueLimit), pending: map[string]struct{}{}, subs: map[uint32]*sub{}}
		c.lastRead.Store(time.Now().UnixNano())
		s.mu.Lock()
		if s.closed {
			s.mu.Unlock()
			nc.Close()
			return
		} else {
			s.up = c
			s.upSids = map[string]uint32{}
			for subject := range s.subs {
				s.mirrorLocked(subject)
			}
			s.opts.Logf("linked to upstream %s; mirrored %d subjects", RedactURL(s.opts.Upstream), len(s.upSids))
			s.mu.Unlock()
		}
		err = s.upstreamLoop(c, br)
		c.w.close(err)
		s.mu.Lock()
		s.up = nil
		s.upSids = map[string]uint32{}
		s.connGoneLocked(c, err)
		s.mu.Unlock()
		s.opts.Logf("upstream link lost: %v", err)
	}
}

// upstreamLoop handles frames from the upstream broker.
func (s *Server) upstreamLoop(c *conn, br *bufio.Reader) error {
	for {
		f, err := decode(br, s.opts.MaxFrame)
		if err != nil {
			return err
		} else {
			c.lastRead.Store(time.Now().UnixNano())
		}
		switch f.op {
		case opMsg:
			s.mu.Lock()
			s.routeLocked(c, f)
			s.mu.Unlock()
		case opDone:
			s.mu.Lock()
			s.dropPendingLocked(f.subject)
			s.mu.Unlock()
		case opPing:
			c.w.send(mustEncode(frame{op: opPong}))
		case opPong:
		case opErr:
			return fmt.Errorf("upstream error: %s", f.data)
		default:
			return fmt.Errorf("broker: unexpected frame op %d from upstream", f.op)
		}
	}
}
