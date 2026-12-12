package main

import (
	"encoding/json"
	"fmt"
	"math"
	"os"
	"strings"
	"sync"
	"time"
	"unicode"

	"smt/broker"
)

const brokerURLVar = "SMT_BROKER_URL"
const brokerClusterVar = "SMT_CLUSTER"
const brokerStartupTimeoutVar = "SMT_BROKER_STARTUP_TIMEOUT_MS"
const brokerDefaultStartupTimeout = 60 * time.Second
const brokerDefaultReconnectWait = time.Second
const mailboxSizeVar = "SMT_MAILBOX_SIZE"
const controlMailboxSizeVar = "SMT_CONTROL_MAILBOX_SIZE"

// brokerDefaultURL is where a process looks for the broker when SMT_BROKER_URL is unset.
const brokerDefaultURL = "smt://127.0.0.1:4280"

var brokerConn *broker.Conn
var brokerConnMu sync.Mutex
var activeTransport objectTransport = brokerCoreTransport{}

type objectTransport interface {
	Init() error
	SubjectForObject(id string) string
	Subscribe(subject string, handler func(MessageRequest, brokerResponder)) error
	Request(subject string, req MessageRequest, timeout time.Duration) (ReplyRequest, error)
	Close()
}

type brokerCoreTransport struct{}

type brokerResponder interface {
	Respond([]byte) error
}

func brokerURL() string {
	if url := os.Getenv(brokerURLVar); url != "" {
		return url
	}
	return brokerDefaultURL
}

// brokerURLForLog is brokerURL with its token replaced by REDACTED, for log
// lines and error messages.
func brokerURLForLog() string {
	return broker.RedactURL(brokerURL())
}

func brokerClusterName() string {
	name := os.Getenv(brokerClusterVar)
	if name == "" {
		name = "default"
	}
	return brokerSubjectToken(name)
}

func brokerStartupTimeout() time.Duration {
	raw := os.Getenv(brokerStartupTimeoutVar)
	if raw == "" {
		return brokerDefaultStartupTimeout
	}
	var ms int
	if _, err := fmt.Sscanf(raw, "%d", &ms); err != nil || ms < 0 {
		return brokerDefaultStartupTimeout
	}
	return time.Duration(ms) * time.Millisecond
}

func brokerSubjectToken(s string) string {
	var b strings.Builder
	for _, r := range s {
		if unicode.IsLetter(r) || unicode.IsDigit(r) || r == '_' || r == '-' {
			b.WriteRune(r)
		} else {
			b.WriteByte('_')
		}
	}
	if b.Len() == 0 {
		return "default"
	}
	return b.String()
}

func brokerSubjectForObject(id string) string {
	return activeTransport.SubjectForObject(id)
}

func (brokerCoreTransport) SubjectForObject(id string) string {
	return "smt." + brokerClusterName() + ".obj." + brokerSubjectToken(id) + ".call"
}

func initBrokerTransport() error {
	return activeTransport.Init()
}

func (brokerCoreTransport) Init() error {
	brokerConnMu.Lock()
	defer brokerConnMu.Unlock()
	if brokerConn != nil {
		return nil
	}
	deadline := time.Now().Add(brokerStartupTimeout())
	var lastErr error
	for {
		nc, err := broker.Connect(brokerURL(), broker.ClientOptions{
			Name:          brokerClientName(),
			DialTimeout:   2 * time.Second,
			ReconnectWait: brokerDefaultReconnectWait,
			Logf: func(format string, args ...any) {
				logInfo("[broker client] "+format+"\n", args...)
			},
		})
		if err == nil {
			brokerConn = nc
			return nil
		}
		lastErr = err
		if time.Now().After(deadline) {
			return fmt.Errorf("connect to broker %s within %s: %w", brokerURLForLog(), brokerStartupTimeout(), lastErr)
		}
		time.Sleep(brokerDefaultReconnectWait)
	}
}

func (obj *ObjectServer) startBrokerReceiver() error {
	obj.ensureMailbox()
	subject := brokerSubjectForObject(obj.id)
	return activeTransport.Subscribe(subject, func(req MessageRequest, msg brokerResponder) {
		obj.dispatchBrokerCall(req, msg)
	})
}

func (brokerCoreTransport) Subscribe(subject string, handler func(MessageRequest, brokerResponder)) error {
	if err := initBrokerTransport(); err != nil {
		return err
	}
	_, err := brokerConn.Subscribe(subject, func(msg *broker.Msg) {
		go func() {
			var req MessageRequest
			if err := json.Unmarshal(msg.Data, &req); err != nil {
				_ = msg.Respond(replyBytes(ReplyRequest{Signaled: true, SignalMsg: "bad broker message: " + err.Error()}))
				return
			}
			handler(req, msg)
		}()
	})
	if err != nil {
		return fmt.Errorf("subscribe %s: %w", subject, err)
	}
	return brokerConn.Flush(10 * time.Second)
}

// brokerClientName names this process in the broker's trace: its command and pid.
func brokerClientName() string {
	role := "smt"
	if len(os.Args) > 1 {
		role = os.Args[1]
	} else {
	}
	return fmt.Sprintf("%s:%d", role, os.Getpid())
}

func (obj *ObjectServer) dispatchBrokerCall(req MessageRequest, msg brokerResponder) {
	runtimeCounters.callsIn.Add(1)
	obj.callsReceived.Add(1)
	if obj.serviceConcurrentMethod(req.Method) { go obj.replyToBrokerControlCall(req, msg); return } else {}
	if obj.isActiveChain(req.ChainID) {
		obj.replyToBrokerCall(req, msg)
		return
	}
	call := objectBrokerCall{req: req, msg: msg}
	if isControlMethod(req.Method) || obj.processControlMethod(req.Method) {
		select {
		case obj.controlMailbox <- call:
		default:
			obj.rejectBrokerCall(req, msg, "control mailbox full")
		}
		return
	}
	select {
	case obj.mailbox <- call:
	default:
		obj.rejectBrokerCall(req, msg, "mailbox full")
	}
}

func (obj *ObjectServer) ensureMailbox() {
	obj.mailboxOnce.Do(func() {
		obj.mailbox = make(chan objectBrokerCall, positiveEnvInt(mailboxSizeVar, 1024))
		obj.controlMailbox = make(chan objectBrokerCall, positiveEnvInt(controlMailboxSizeVar, 128))
		go obj.runMailbox()
		go obj.runControlMailbox()
	})
}

func positiveEnvInt(name string, fallback int) int {
	n := envInt(name, fallback)
	if n <= 0 {
		return fallback
	}
	return n
}

func (obj *ObjectServer) runMailbox() {
	for call := range obj.mailbox {
		obj.replyToBrokerCall(call.req, call.msg)
	}
}

func (obj *ObjectServer) runControlMailbox() {
	for call := range obj.controlMailbox {
		obj.replyToBrokerControlCall(call.req, call.msg)
	}
}

func (obj *ObjectServer) replyToBrokerControlCall(req MessageRequest, msg brokerResponder) {
	reply := dispatchToReply(req.MsgID, func() Value {
		return obj.callMethod(req.Method, req.Args)
	})
	obj.callsCompleted.Add(1)
	_ = msg.Respond(replyBytes(reply))
}

func (obj *ObjectServer) replyToBrokerCall(req MessageRequest, msg brokerResponder) {
	traceGeneration := obj.trace.begin(obj.id, req)
	finish := obj.trackCall(req.MsgID, req.ChainID, req.Method, obj.id, "executing")
	defer finish()
	prev := obj.setActiveChain(req.ChainID)
	defer obj.restoreActiveChain(prev)
	reply := dispatchToReply(req.MsgID, func() Value {
		return obj.callMethod(req.Method, req.Args)
	})
	obj.callsCompleted.Add(1)
	obj.trace.finish(traceGeneration, reply)
	_ = msg.Respond(replyBytes(reply))
}

func (obj *ObjectServer) rejectBrokerCall(req MessageRequest, msg brokerResponder, reason string) {
	traceGeneration := obj.trace.begin(obj.id, req)
	obj.trace.finish(traceGeneration, ReplyRequest{MsgID: req.MsgID, Signaled: true, SignalMsg: reason, Result: Nil})
	runtimeCounters.queueFull.Add(1)
	obj.mailboxRejected.Add(1)
	_ = msg.Respond(replyBytes(ReplyRequest{
		MsgID:     req.MsgID,
		Signaled:  true,
		SignalMsg: reason + " on " + obj.id + " while handling " + req.Method,
	}))
}

func isControlMethod(method string) bool {
	switch method {
	case "pulse:", "class", "__inspectJson", "__metricsJson", "__debugStart:", "__debugCommand:", "__debugJson", "__trace:", "__traceJson", "__nativeSnapshotJson", "__controlState", "__controlOwner", "__controlOwner:", "__controlConfigure:owner:children:", "__forceShutdown":
		return true
	default:
		return false
	}
}

func (obj *ObjectServer) isActiveChain(chainID string) bool {
	if chainID == "" {
		return false
	}
	obj.activeChainMu.RLock()
	ok := obj.activeChainID == chainID
	obj.activeChainMu.RUnlock()
	return ok
}

func (obj *ObjectServer) setActiveChain(chainID string) string {
	obj.activeChainMu.Lock()
	prev := obj.activeChainID
	obj.activeChainID = chainID
	obj.activeChainMu.Unlock()
	return prev
}

func (obj *ObjectServer) restoreActiveChain(chainID string) {
	obj.activeChainMu.Lock()
	obj.activeChainID = chainID
	obj.activeChainMu.Unlock()
}

func (obj *ObjectServer) currentChainID() string {
	obj.activeChainMu.RLock()
	chainID := obj.activeChainID
	obj.activeChainMu.RUnlock()
	return chainID
}

func (c *Coordinator) startBrokerReceiver() error {
	subject := brokerSubjectForObject(coordinatorID)
	return activeTransport.Subscribe(subject, func(req MessageRequest, msg brokerResponder) {
		runtimeCounters.callsIn.Add(1)
		traceGeneration := c.trace.begin(coordinatorID, req)
		reply := dispatchToReply(req.MsgID, func() Value {
			return c.dispatchCoordinatorMethod(req.Method, req.Args)
		})
		c.trace.finish(traceGeneration, reply)
		_ = msg.Respond(replyBytes(reply))
	})
}

func sendBrokerCall(subject string, method string, args []Value, timeout time.Duration) (ReplyRequest, error) {
	return sendBrokerCallWithChain(subject, method, args, timeout, "")
}

func sendBrokerCallWithChain(subject string, method string, args []Value, timeout time.Duration, chainID string) (ReplyRequest, error) {
	return sendBrokerCallFrom(subject, method, args, timeout, chainID, "")
}

func sendBrokerCallFrom(subject string, method string, args []Value, timeout time.Duration, chainID, sender string) (ReplyRequest, error) {
	if subject == "" {
		return ReplyRequest{}, fmt.Errorf("missing broker subject")
	}
	msgID := newUUID()
	if chainID == "" {
		chainID = msgID
	}
	req := MessageRequest{
		Sender: sender,
		MsgID:   msgID,
		ChainID: chainID,
		Method:  method,
		Args:    args,
	}
	return activeTransport.Request(subject, req, timeout)
}

func (brokerCoreTransport) Request(subject string, req MessageRequest, timeout time.Duration) (ReplyRequest, error) {
	body, _ := json.Marshal(req)
	maxCallBytes := brokerMaxCallBytes()
	if len(body) > maxCallBytes {
		return ReplyRequest{}, fmt.Errorf("broker call %s.%s encoded to %d bytes, maximum is %d; raise %s on every process together", subject, req.Method, len(body), maxCallBytes, brokerMaxCallBytesVar)
	}
	if err := initBrokerTransport(); err != nil {
		return ReplyRequest{}, err
	}
	runtimeCounters.callsOut.Add(1)
	msg, err := brokerConn.Request(subject, body, timeout)
	if err != nil {
		recordBrokerError(err)
		return ReplyRequest{}, err
	}
	var reply ReplyRequest
	if err := json.Unmarshal(msg.Data, &reply); err != nil {
		return ReplyRequest{}, err
	}
	return reply, nil
}

func (brokerCoreTransport) Close() {
	brokerConnMu.Lock()
	defer brokerConnMu.Unlock()
	if brokerConn != nil {
		brokerConn.Close()
		brokerConn = nil
	}
}

func (obj *ObjectServer) sendMessageBroker(entry ObjectEntry, method string, args []Value) Value {
	return obj.sendMessageBrokerWithTimeout(entry, method, args, messageCallTimeout(method, args))
}

func (obj *ObjectServer) sendMessageBrokerWithTimeout(entry ObjectEntry, method string, args []Value, timeout time.Duration) Value {
	finish := obj.trackCall(newUUID(), obj.currentChainID(), method, entry.ID, "waiting")
	defer finish()
	reply, err := sendBrokerCallFrom(entry.Subject, method, args, timeout, obj.currentChainID(), obj.id)
	if err != nil {
		fmt.Fprintf(os.Stderr, "[%s] sendMessage broker error: %v\n", obj.id, err)
		panic(signalError{msg: fmt.Sprintf("send %s to object %s: %v", method, entry.ID, err)})
	}
	if reply.Signaled {
		panic(signalError{msg: reply.SignalMsg})
	}
	return reply.Result
}

func messageCallTimeout(method string, args []Value) time.Duration {
	const defaultTimeout = 30 * time.Second
	const responseOverhead = 5 * time.Second
	argumentIndex := -1
	switch method {
	case "prepareClass:", "prepareSource:":
		return spawnTimeout() + defaultTimeout + responseOverhead
	case "call:arguments:", "check:selector:arguments:expect:":
		return defaultTimeout + responseOverhead
	case "await:", "awaitPromise:":
		argumentIndex = 0
	case "parallelSend:withEach:timeoutMs:", "call:arguments:timeoutMs:":
		argumentIndex = 2
	case "getWithTimeout:timeoutMs:", "get:timeoutMs:":
		argumentIndex = 1
	}
	if argumentIndex < 0 || len(args) <= argumentIndex {
		return defaultTimeout
	}
	timeout, ok := messageTimeoutFromMilliseconds(args[argumentIndex])
	if !ok {
		return defaultTimeout
	}
	const maxDuration = time.Duration(1<<63 - 1)
	if timeout > maxDuration-responseOverhead {
		return maxDuration
	}
	return timeout + responseOverhead
}

func messageTimeoutFromMilliseconds(value Value) (time.Duration, bool) {
	const maxDurationMilliseconds = float64((1<<63 - 1) / int64(time.Millisecond))
	if value.Kind != "number" || value.Num <= 0 || math.IsNaN(value.Num) || math.IsInf(value.Num, 0) || value.Num > maxDurationMilliseconds {
		return 0, false
	}
	return time.Duration(value.Num * float64(time.Millisecond)), true
}

// brokerMaxReplyBytes is the largest reply that fits in one broker frame,
// leaving room for the frame's subject and headers.
const brokerMaxReplyBytes = broker.DefaultMaxFrame - 64*1024

// replyBytes encodes a reply.  A reply too large for one broker frame
// becomes an error saying so; sent as it was, the broker would close the
// object's connection, failing every call the object had open.
func replyBytes(reply ReplyRequest) []byte {
	body, _ := json.Marshal(reply)
	if len(body) > brokerMaxReplyBytes {
		body, _ = json.Marshal(ReplyRequest{MsgID: reply.MsgID, Signaled: true, SignalMsg: fmt.Sprintf("reply encoded to %d bytes, larger than the broker's %d byte limit for one reply", len(body), brokerMaxReplyBytes)})
	} else {
	}
	return body
}
