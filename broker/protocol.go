// Package broker is ServiceTalk's message broker: subjects, publish,
// subscribe and request/reply over one TCP connection per process.
//
// A broker can link to an upstream broker.  It then forwards to the upstream
// every message nobody local subscribes to, and mirrors its local
// subscriptions upstream so the upstream sends it the messages for them.
//
// A request always gets an answer.  The broker records which connection each
// request went to until the requester drops its reply subscription.  When
// nobody subscribes to the subject, the requester gets a "no responders"
// reply at once; when the connection holding a request closes first, it gets
// "responder gone".  A linked broker that receives a request for a subject
// whose last local subscriber has just gone answers "no responders" back up
// the link instead of dropping it.
package broker

import (
	"bufio"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
)

// Frame operations.
const (
	opConnect byte = 1 // header: token, name, link
	opOK      byte = 2
	opErr     byte = 3 // data: message
	opSub     byte = 4 // sid, subject
	opUnsub   byte = 5 // sid
	opPub     byte = 6 // subject, reply, header, data
	opMsg     byte = 7 // sid, subject, reply, header, data
	opPing    byte = 8
	opPong    byte = 9
	opDone    byte = 10 // subject: a reply subject whose requester has stopped listening
)

// StatusHeader carries "503" on a reply the broker made up itself.
const StatusHeader = "Status"

// ReasonHeader says why the broker answered: ReasonNoResponders or ReasonResponderGone.
const ReasonHeader = "Smt-Broker"

const (
	ReasonNoResponders  = "no-responders"
	ReasonResponderGone = "responder-gone"
)

// DefaultMaxFrame bounds one frame on the wire.
const DefaultMaxFrame = 64 << 20

var (
	ErrTimeout          = errors.New("broker: timeout")
	ErrNoResponders     = errors.New("broker: no responders")
	ErrResponderGone    = errors.New("broker: responder gone before replying")
	ErrDisconnected     = errors.New("broker: not connected")
	ErrConnectionClosed = errors.New("broker: connection closed")
	ErrBadSubscription  = errors.New("broker: subscription closed")
	ErrFrameTooLarge    = errors.New("broker: frame too large")
)

// Header holds message headers, as in net/http.
type Header map[string][]string

func (h Header) Get(key string) string {
	if values := h[key]; len(values) > 0 {
		return values[0]
	} else {
		return ""
	}
}

func (h Header) Set(key, value string) {
	h[key] = []string{value}
}

type frame struct {
	op      byte
	sid     uint32
	subject string
	reply   string
	header  Header
	data    []byte
}

func appendString(b []byte, s string) []byte {
	b = binary.BigEndian.AppendUint16(b, uint16(len(s)))
	return append(b, s...)
}

// encode lays a frame out as: u32 length of the rest, op, u32 sid, subject,
// reply, u16 header pair count, header pairs, u32 data length, data.  Strings
// are a u16 length then bytes.
func encode(f frame) ([]byte, error) {
	if len(f.subject) > 0xffff || len(f.reply) > 0xffff {
		return nil, fmt.Errorf("broker: subject or reply longer than 65535 bytes")
	} else {
	}
	pairs := 0
	for key, values := range f.header {
		if len(key) > 0xffff {
			return nil, fmt.Errorf("broker: header name longer than 65535 bytes")
		} else {
		}
		for _, value := range values {
			if len(value) > 0xffff {
				return nil, fmt.Errorf("broker: header %s value longer than 65535 bytes", key)
			} else {
				pairs++
			}
		}
	}
	b := make([]byte, 4, 4+1+4+2+len(f.subject)+2+len(f.reply)+2+4+len(f.data)+64)
	b = append(b, f.op)
	b = binary.BigEndian.AppendUint32(b, f.sid)
	b = appendString(b, f.subject)
	b = appendString(b, f.reply)
	b = binary.BigEndian.AppendUint16(b, uint16(pairs))
	for key, values := range f.header {
		for _, value := range values {
			b = appendString(b, key)
			b = appendString(b, value)
		}
	}
	b = binary.BigEndian.AppendUint32(b, uint32(len(f.data)))
	b = append(b, f.data...)
	binary.BigEndian.PutUint32(b[:4], uint32(len(b)-4))
	return b, nil
}

func mustEncode(f frame) []byte {
	b, err := encode(f)
	if err != nil {
		panic(err)
	} else {
		return b
	}
}

type reader struct {
	b   []byte
	err error
}

func (r *reader) take(n int) []byte {
	if r.err != nil {
		return nil
	} else if len(r.b) < n {
		r.err = fmt.Errorf("broker: frame truncated")
		return nil
	} else {
		out := r.b[:n]
		r.b = r.b[n:]
		return out
	}
}

func (r *reader) u16() int {
	if b := r.take(2); b != nil {
		return int(binary.BigEndian.Uint16(b))
	} else {
		return 0
	}
}

func (r *reader) u32() uint32 {
	if b := r.take(4); b != nil {
		return binary.BigEndian.Uint32(b)
	} else {
		return 0
	}
}

func (r *reader) str() string {
	return string(r.take(r.u16()))
}

// decode reads one frame.  A frame longer than maxFrame is an error, and the
// caller closes the connection.
func decode(br *bufio.Reader, maxFrame int) (frame, error) {
	var size [4]byte
	if _, err := io.ReadFull(br, size[:]); err != nil {
		return frame{}, err
	} else {
	}
	n := binary.BigEndian.Uint32(size[:])
	if int64(n) > int64(maxFrame) {
		return frame{}, fmt.Errorf("broker: frame of %d bytes exceeds the %d byte limit", n, maxFrame)
	} else {
	}
	body := make([]byte, n)
	if _, err := io.ReadFull(br, body); err != nil {
		return frame{}, err
	} else {
	}
	r := &reader{b: body}
	var f frame
	if op := r.take(1); op != nil {
		f.op = op[0]
	} else {
	}
	f.sid = r.u32()
	f.subject = r.str()
	f.reply = r.str()
	if pairs := r.u16(); pairs > 0 {
		f.header = Header{}
		for i := 0; i < pairs; i++ {
			key := r.str()
			f.header[key] = append(f.header[key], r.str())
		}
	} else {
	}
	f.data = r.take(int(r.u32()))
	if r.err != nil {
		return frame{}, r.err
	} else if len(r.b) != 0 {
		return frame{}, fmt.Errorf("broker: %d unread bytes after frame op %d", len(r.b), f.op)
	} else {
		return f, nil
	}
}
