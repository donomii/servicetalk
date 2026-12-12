package broker

import (
	"bufio"
	"errors"
	"fmt"
	"net"
	"strings"
	"sync"
	"testing"
	"time"
)

func quietLog(string, ...any) {}

func startServer(t *testing.T, opts Options) *Server {
	t.Helper()
	if opts.Logf == nil {
		opts.Logf = quietLog
	} else {
	}
	s, err := Listen("127.0.0.1:0", opts)
	if err != nil {
		t.Fatal(err)
	} else {
		t.Cleanup(s.Shutdown)
	}
	return s
}

func dial(t *testing.T, url string) *Conn {
	t.Helper()
	c, err := Connect(url, ClientOptions{Name: t.Name(), Logf: quietLog})
	if err != nil {
		t.Fatal(err)
	} else {
		t.Cleanup(c.Close)
	}
	return c
}

func echo(t *testing.T, c *Conn, subject string) {
	t.Helper()
	if _, err := c.Subscribe(subject, func(m *Msg) { m.Respond(append([]byte("echo:"), m.Data...)) }); err != nil {
		t.Fatal(err)
	} else if err := c.Flush(time.Second); err != nil {
		t.Fatal(err)
	} else {
	}
}

// eventually retries check until it passes or a deadline passes.
func eventually(t *testing.T, what string, check func() bool) {
	t.Helper()
	deadline := time.Now().Add(5 * time.Second)
	for !check() {
		if time.Now().After(deadline) {
			t.Fatalf("timed out waiting for %s", what)
		} else {
			time.Sleep(10 * time.Millisecond)
		}
	}
}

func TestRequestReply(t *testing.T) {
	s := startServer(t, Options{})
	echo(t, dial(t, s.ClientURL()), "svc")
	reply, err := dial(t, s.ClientURL()).Request("svc", []byte("hi"), time.Second)
	if err != nil || string(reply.Data) != "echo:hi" {
		t.Fatalf("request = %v, %v; want echo:hi", reply, err)
	} else {
	}
	eventually(t, "the request record to clear", func() bool { return s.Stats().Pending == 0 })
}

func TestHeadersArrive(t *testing.T) {
	s := startServer(t, Options{})
	responder := dial(t, s.ClientURL())
	responder.Subscribe("svc", func(m *Msg) {
		h := Header{}
		h.Set("Smt-Spawn", m.Header.Get("X-In"))
		m.RespondMsg(&Msg{Header: h})
	})
	responder.Flush(time.Second)
	h := Header{}
	h.Set("X-In", "accepted")
	reply, err := dial(t, s.ClientURL()).RequestMsg(&Msg{Subject: "svc", Header: h}, time.Second)
	if err != nil || reply.Header.Get("Smt-Spawn") != "accepted" {
		t.Fatalf("reply = %+v, %v; want header Smt-Spawn: accepted", reply, err)
	} else {
	}
}

func TestNoRespondersAtOnce(t *testing.T) {
	s := startServer(t, Options{})
	started := time.Now()
	_, err := dial(t, s.ClientURL()).Request("nobody", nil, 5*time.Second)
	if !errors.Is(err, ErrNoResponders) || time.Since(started) > time.Second {
		t.Fatalf("request = %v after %s; want ErrNoResponders at once", err, time.Since(started))
	} else {
	}
}

func TestWrongTokenRefused(t *testing.T) {
	s := startServer(t, Options{Token: "right"})
	if _, err := Connect("smt://wrong@"+s.Addr(), ClientOptions{Logf: quietLog}); err == nil || !strings.Contains(err.Error(), "authorization failed") {
		t.Fatalf("connect with the wrong token = %v, want authorization failed", err)
	} else if _, err := Connect("smt://right@"+s.Addr(), ClientOptions{Logf: quietLog}); err != nil {
		t.Fatalf("connect with the right token: %v", err)
	} else {
	}
}

// holder subscribes to subject and never answers; it reports each request it gets.
func holder(t *testing.T, c *Conn, subject string) chan *Msg {
	t.Helper()
	got := make(chan *Msg, 16)
	if _, err := c.Subscribe(subject, func(m *Msg) { got <- m }); err != nil {
		t.Fatal(err)
	} else if err := c.Flush(time.Second); err != nil {
		t.Fatal(err)
	} else {
	}
	return got
}

func requestAsync(c *Conn, subject string, timeout time.Duration) chan error {
	done := make(chan error, 1)
	go func() {
		_, err := c.Request(subject, nil, timeout)
		done <- err
	}()
	return done
}

func waitErr(t *testing.T, done chan error, within time.Duration) error {
	t.Helper()
	select {
	case err := <-done:
		return err
	case <-time.After(within):
		t.Fatalf("no answer within %s", within)
		return nil
	}
}

func TestResponderGoneWhileHoldingRequest(t *testing.T) {
	s := startServer(t, Options{})
	responder := dial(t, s.ClientURL())
	got := holder(t, responder, "svc")
	done := requestAsync(dial(t, s.ClientURL()), "svc", 10*time.Second)
	<-got
	responder.Close()
	if err := waitErr(t, done, time.Second); !errors.Is(err, ErrResponderGone) {
		t.Fatalf("request = %v, want ErrResponderGone", err)
	} else {
	}
}

// A requester reading several replies (acknowledgement, then result) sees the
// acknowledgement and then "responder gone".
func TestAcknowledgedThenResponderGone(t *testing.T) {
	s := startServer(t, Options{})
	responder := dial(t, s.ClientURL())
	responder.Subscribe("spawn", func(m *Msg) {
		h := Header{}
		h.Set("Smt-Spawn", "accepted")
		m.RespondMsg(&Msg{Header: h})
		responder.Close()
	})
	responder.Flush(time.Second)
	requester := dial(t, s.ClientURL())
	inbox := NewInbox()
	sub, _ := requester.SubscribeSync(inbox)
	requester.PublishRequest("spawn", inbox, nil)
	ack, err := sub.NextMsg(time.Second)
	if err != nil || ack.Header.Get("Smt-Spawn") != "accepted" {
		t.Fatalf("first reply = %+v, %v; want the acknowledgement", ack, err)
	} else if next, err := sub.NextMsg(time.Second); err != nil || !errors.Is(StatusError(next), ErrResponderGone) {
		t.Fatalf("second reply = %+v, %v; want responder gone", next, err)
	} else {
	}
}

func TestRequestEndsWhenBrokerGoes(t *testing.T) {
	s := startServer(t, Options{})
	holder(t, dial(t, s.ClientURL()), "svc")
	done := requestAsync(dial(t, s.ClientURL()), "svc", 10*time.Second)
	time.Sleep(50 * time.Millisecond)
	s.Shutdown()
	if err := waitErr(t, done, time.Second); !errors.Is(err, ErrDisconnected) {
		t.Fatalf("request = %v, want ErrDisconnected", err)
	} else {
	}
}

func TestClientResubscribesAfterBrokerRestart(t *testing.T) {
	s := startServer(t, Options{})
	addr := s.Addr()
	responder, err := Connect(s.ClientURL(), ClientOptions{Logf: quietLog, ReconnectWait: 20 * time.Millisecond})
	if err != nil {
		t.Fatal(err)
	} else {
		defer responder.Close()
	}
	echo(t, responder, "svc")
	s.Shutdown()
	eventually(t, "the client to notice", func() bool { return !responder.Connected() })
	again, err := Listen(addr, Options{Logf: quietLog})
	if err != nil {
		t.Fatal(err)
	} else {
		defer again.Shutdown()
	}
	eventually(t, "the client to reconnect", responder.Connected)
	requester := dial(t, again.ClientURL())
	eventually(t, "the subscription to return", func() bool {
		reply, err := requester.Request("svc", []byte("x"), time.Second)
		return err == nil && string(reply.Data) == "echo:x"
	})
}

func TestFanOutDeliversToEverySubscriber(t *testing.T) {
	s := startServer(t, Options{})
	var mu sync.Mutex
	seen := 0
	for i := 0; i < 3; i++ {
		c := dial(t, s.ClientURL())
		c.Subscribe("news", func(*Msg) { mu.Lock(); seen++; mu.Unlock() })
		c.Flush(time.Second)
	}
	dial(t, s.ClientURL()).Publish("news", []byte("x"))
	eventually(t, "three deliveries", func() bool { mu.Lock(); defer mu.Unlock(); return seen == 3 })
}

func TestOversizedFrameClosesConnection(t *testing.T) {
	s := startServer(t, Options{MaxFrame: 1024})
	c := dial(t, s.ClientURL())
	c.Publish("big", make([]byte, 4096))
	eventually(t, "the broker to drop the connection", func() bool { return s.Stats().Conns == 0 })
}

// A client refuses to send a frame over its limit, so its connection and
// everything waiting on it survive.
func TestClientRefusesOversizedFrame(t *testing.T) {
	s := startServer(t, Options{})
	c, err := Connect(s.ClientURL(), ClientOptions{Name: t.Name(), Logf: quietLog, MaxFrame: 1024})
	if err != nil {
		t.Fatal(err)
	} else {
		t.Cleanup(c.Close)
	}
	echo(t, c, "echo")
	if err := c.Publish("big", make([]byte, 4096)); !errors.Is(err, ErrFrameTooLarge) {
		t.Fatalf("Publish of 4096 bytes = %v, want ErrFrameTooLarge", err)
	} else if reply, err := c.Request("echo", []byte("hi"), time.Second); err != nil || string(reply.Data) != "echo:hi" {
		t.Fatalf("request after the refused frame = %v, %v; the connection should still work", reply, err)
	} else {
	}
}

// ---- linked brokers ----------------------------------------------------------

func linked(t *testing.T) (hub, leaf *Server) {
	t.Helper()
	hub = startServer(t, Options{Token: "tok", Name: "hub"})
	leaf = startServer(t, Options{Token: "tok", Name: "leaf", Upstream: "smt://tok@" + hub.Addr(), ReconnectWait: 20 * time.Millisecond})
	eventually(t, "the leaf to link", func() bool { return leaf.Stats().Upstream })
	return hub, leaf
}

func tokenURL(s *Server) string {
	return "smt://tok@" + s.Addr()
}

func TestLinkedRequestsBothWays(t *testing.T) {
	hub, leaf := linked(t)
	echo(t, dial(t, tokenURL(leaf)), "on-leaf")
	echo(t, dial(t, tokenURL(hub)), "on-hub")
	fromHub := dial(t, tokenURL(hub))
	fromLeaf := dial(t, tokenURL(leaf))
	eventually(t, "a hub requester to reach the leaf responder", func() bool {
		reply, err := fromHub.Request("on-leaf", []byte("a"), time.Second)
		return err == nil && string(reply.Data) == "echo:a"
	})
	if reply, err := fromLeaf.Request("on-hub", []byte("b"), time.Second); err != nil || string(reply.Data) != "echo:b" {
		t.Fatalf("leaf to hub = %v, %v", reply, err)
	} else if reply, err := fromLeaf.Request("on-leaf", []byte("c"), time.Second); err != nil || string(reply.Data) != "echo:c" {
		t.Fatalf("leaf to leaf = %v, %v", reply, err)
	} else if _, err := fromLeaf.Request("nowhere", nil, 5*time.Second); !errors.Is(err, ErrNoResponders) {
		t.Fatalf("leaf to nobody = %v, want ErrNoResponders", err)
	} else {
	}
	eventually(t, "request records to clear", func() bool { return hub.Stats().Pending == 0 && leaf.Stats().Pending == 0 })
}

// A request answered on the leaf sends nothing up the link: its reply
// subject is not mirrored, and the hub routes nothing.
func TestLeafLocalRequestSendsNothingUpstream(t *testing.T) {
	var mu sync.Mutex
	var hubLines []string
	hub := startServer(t, Options{Token: "tok", Name: "hub", Logf: func(format string, args ...any) {
		mu.Lock()
		hubLines = append(hubLines, fmt.Sprintf(format, args...))
		mu.Unlock()
	}})
	hub.SetTrace(true)
	leaf := startServer(t, Options{Token: "tok", Name: "leaf", Upstream: "smt://tok@" + hub.Addr()})
	eventually(t, "the leaf to link", func() bool { return leaf.Stats().Upstream })
	echo(t, dial(t, tokenURL(leaf)), "local")
	eventually(t, "the hub to learn of the responder", func() bool { return hub.Stats().Subjects == 1 })
	requester := dial(t, tokenURL(leaf))
	for i := 0; i < 5; i++ {
		if _, err := requester.Request("local", nil, time.Second); err != nil {
			t.Fatal(err)
		} else {
		}
	}
	requester.Flush(time.Second)
	mu.Lock()
	defer mu.Unlock()
	for _, line := range hubLines {
		if strings.Contains(line, InboxPrefix) || strings.Contains(line, " PUB ") {
			t.Fatalf("the hub saw a leaf-local request: %s", line)
		} else {
		}
	}
}

func TestLinkedResponderGone(t *testing.T) {
	hub, leaf := linked(t)
	responder := dial(t, tokenURL(leaf))
	got := holder(t, responder, "svc")
	eventually(t, "the hub to learn of the subscription", func() bool { return hub.Stats().Subjects > 0 })
	done := requestAsync(dial(t, tokenURL(hub)), "svc", 10*time.Second)
	<-got
	responder.Close()
	if err := waitErr(t, done, time.Second); !errors.Is(err, ErrResponderGone) {
		t.Fatalf("request = %v, want ErrResponderGone", err)
	} else {
	}
}

func TestLinkDropAnswersWaitingRequests(t *testing.T) {
	hub, leaf := linked(t)
	got := holder(t, dial(t, tokenURL(hub)), "svc")
	done := requestAsync(dial(t, tokenURL(leaf)), "svc", 10*time.Second)
	<-got
	hub.Shutdown()
	if err := waitErr(t, done, time.Second); !errors.Is(err, ErrResponderGone) {
		t.Fatalf("request = %v, want ErrResponderGone", err)
	} else {
	}
}

// When the hub forgets a request (its requester gave up), the leaf holding it
// forgets it too.
func TestLinkedRequestRecordClearsAfterRequesterGivesUp(t *testing.T) {
	hub, leaf := linked(t)
	holder(t, dial(t, tokenURL(leaf)), "svc")
	eventually(t, "the hub to learn of the subscription", func() bool { return hub.Stats().Subjects > 0 })
	done := requestAsync(dial(t, tokenURL(hub)), "svc", 100*time.Millisecond)
	if err := waitErr(t, done, time.Second); !errors.Is(err, ErrTimeout) {
		t.Fatalf("request = %v, want ErrTimeout", err)
	} else {
	}
	eventually(t, "both brokers to forget the request", func() bool { return hub.Stats().Pending == 0 && leaf.Stats().Pending == 0 })
}

// A leaf that gets a request from its upstream for a subject nobody local
// subscribes to any more answers "no responders" back up the link, instead of
// dropping it.
func TestLeafAnswersRequestForVanishedSubscriber(t *testing.T) {
	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	} else {
		defer ln.Close()
	}
	startServer(t, Options{Upstream: "smt://" + ln.Addr().String()})
	nc, err := ln.Accept()
	if err != nil {
		t.Fatal(err)
	} else {
		defer nc.Close()
	}
	br := bufio.NewReader(nc)
	if hello, err := decode(br, DefaultMaxFrame); err != nil || hello.op != opConnect || hello.header.Get("link") != "1" {
		t.Fatalf("leaf hello = %+v, %v", hello, err)
	} else {
	}
	nc.Write(mustEncode(frame{op: opOK}))
	nc.Write(mustEncode(frame{op: opMsg, sid: 1, subject: "gone", reply: "_INBOX.x"}))
	nc.SetReadDeadline(time.Now().Add(2 * time.Second))
	for {
		f, err := decode(br, DefaultMaxFrame)
		if err != nil {
			t.Fatalf("no answer from the leaf: %v", err)
		} else if f.op == opPub && f.subject == "_INBOX.x" {
			if f.header.Get(StatusHeader) != "503" || f.header.Get(ReasonHeader) != ReasonNoResponders {
				t.Fatalf("leaf answered %+v, want 503 no-responders", f)
			} else {
				return
			}
		} else {
		}
	}
}

func TestParseURL(t *testing.T) {
	for _, tc := range []struct{ in, addr, token string }{
		{"smt://tok@127.0.0.1:4280", "127.0.0.1:4280", "tok"},
		{"127.0.0.1:4280", "127.0.0.1:4280", ""},
	} {
		addr, token, err := ParseURL(tc.in)
		if err != nil || addr != tc.addr || token != tc.token {
			t.Errorf("ParseURL(%q) = %q, %q, %v", tc.in, addr, token, err)
		} else {
		}
	}
	if _, _, err := ParseURL("nats://127.0.0.1:4222"); err == nil {
		t.Error("ParseURL accepted a nats:// URL")
	} else {
	}
	if got := RedactURL("smt://secret@127.0.0.1:1"); strings.Contains(got, "secret") {
		t.Errorf("RedactURL kept the token: %s", got)
	} else {
	}
}
