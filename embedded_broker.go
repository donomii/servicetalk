package main

import (
	"fmt"
	"os"

	"smt/broker"
)

const embedBrokerVar = "SMT_EMBED_BROKER"

func startEmbeddedBroker() (func(), error) {
	if os.Getenv(embedBrokerVar) != "1" {
		return func() {}, nil
	}
	server, err := broker.Listen("127.0.0.1:0", broker.Options{
		Name: "embedded",
		Logf: func(format string, args ...any) { logInfo("[broker] "+format+"\n", args...) },
	})
	if err != nil {
		return func() {}, fmt.Errorf("start embedded broker: %w", err)
	}
	if err := os.Setenv(brokerURLVar, server.ClientURL()); err != nil {
		server.Shutdown()
		return func() {}, fmt.Errorf("start embedded broker: set %s: %w", brokerURLVar, err)
	}
	// Child object processes inherit the broker URL but must not start another broker.
	if err := os.Unsetenv(embedBrokerVar); err != nil {
		server.Shutdown()
		return func() {}, fmt.Errorf("start embedded broker: clear %s for child processes: %w", embedBrokerVar, err)
	}
	return server.Shutdown, nil
}
