// brokerprobe sends a request to one broker subject at a fixed interval and
// prints what came back for each: a reply, an acknowledgement, "no
// responders", "responder gone", or a timeout.
//
// Each line is: send time (unix ms), outcome, milliseconds to the outcome.
package main

import (
	"errors"
	"flag"
	"fmt"
	"os"
	"strings"
	"sync"
	"time"

	"smt/broker"
)

func main() {
	url := flag.String("url", "", "broker URL, smt://host:port")
	tokenFile := flag.String("token-file", "", "file holding the broker token")
	subject := flag.String("subject", "", "subject to probe")
	every := flag.Duration("every", 50*time.Millisecond, "interval between requests")
	run := flag.Duration("for", 15*time.Second, "how long to probe")
	timeout := flag.Duration("timeout", 3*time.Second, "wait for each reply")
	flag.Parse()
	token, err := os.ReadFile(*tokenFile)
	if err != nil {
		fmt.Fprintln(os.Stderr, "brokerprobe:", err)
		os.Exit(2)
	} else {
	}
	nc, err := broker.Connect(*url, broker.ClientOptions{Name: "brokerprobe", Token: strings.TrimSpace(string(token))})
	if err != nil {
		fmt.Fprintln(os.Stderr, "brokerprobe:", err)
		os.Exit(2)
	} else {
	}
	defer nc.Close()
	var out sync.Mutex
	var wg sync.WaitGroup
	end := time.Now().Add(*run)
	for time.Now().Before(end) {
		wg.Add(1)
		go func(sent time.Time) {
			defer wg.Done()
			msg, err := nc.Request(*subject, []byte("brokerprobe"), *timeout)
			outcome := "reply"
			if errors.Is(err, broker.ErrNoResponders) {
				outcome = "no-responders"
			} else if errors.Is(err, broker.ErrResponderGone) {
				outcome = "responder-gone"
			} else if errors.Is(err, broker.ErrTimeout) {
				outcome = "timeout"
			} else if err != nil {
				outcome = "error:" + err.Error()
			} else if msg.Header.Get("Smt-Spawn") != "" {
				outcome = "ack"
			} else {
			}
			out.Lock()
			fmt.Printf("%d %s %d\n", sent.UnixMilli(), outcome, time.Since(sent).Milliseconds())
			out.Unlock()
		}(time.Now())
		time.Sleep(*every)
	}
	wg.Wait()
}
