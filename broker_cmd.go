package main

import (
	"flag"
	"fmt"
	"os"
	"os/signal"
	"strings"
	"syscall"
	"time"

	"smt/broker"
)

// runBrokerCmd runs the message broker every object, worker and coordinator
// connects to.  With --upstream it links to another broker: messages nobody
// here subscribes to go there, and this broker's subscriptions are mirrored
// there.  The token comes from --token-file, else SMT_BROKER_TOKEN.
func runBrokerCmd(args []string) {
	fs := flag.NewFlagSet("broker", flag.ExitOnError)
	listen := fs.String("listen", "127.0.0.1:4280", "host:port to listen on")
	tokenFile := fs.String("token-file", "", "file holding the token clients must present (default: SMT_BROKER_TOKEN)")
	upstream := fs.String("upstream", "", "broker URL to link to, smt://host:port; the token is added from --token-file")
	name := fs.String("name", "", "name in logs and in the upstream broker's trace")
	trace := fs.Bool("trace", false, "log every message; SIGUSR1 toggles this while running")
	fs.Parse(args)
	token := os.Getenv("SMT_BROKER_TOKEN")
	if *tokenFile != "" {
		raw, err := os.ReadFile(*tokenFile)
		if err != nil {
			fatalf("broker: read token file: %v", err)
		} else {
			token = strings.TrimSpace(string(raw))
		}
	} else {
	}
	upstreamURL := *upstream
	if upstreamURL != "" && token != "" && !strings.Contains(upstreamURL, "@") {
		upstreamURL = strings.Replace(upstreamURL, "smt://", "smt://"+token+"@", 1)
	} else {
	}
	logf := func(format string, args ...any) {
		fmt.Fprintf(os.Stderr, time.Now().Format("2006-01-02T15:04:05.000000")+" [broker] "+format+"\n", args...)
	}
	server, err := broker.Listen(*listen, broker.Options{Token: token, Upstream: upstreamURL, Name: *name, Logf: logf})
	if err != nil {
		fatalf("%v", err)
	} else {
	}
	server.SetTrace(*trace)
	logf("listening on %s; upstream %s", server.Addr(), orNone(broker.RedactURL(upstreamURL)))
	toggleTraceOnSignal(server)
	stop := make(chan os.Signal, 1)
	signal.Notify(stop, os.Interrupt, syscall.SIGTERM)
	received := <-stop
	logf("%v received; shutting down", received)
	server.Shutdown()
}

func orNone(s string) string {
	if s == "" {
		return "none"
	} else {
		return s
	}
}
