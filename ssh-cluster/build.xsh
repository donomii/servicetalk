#!/usr/bin/env xsh
# Build smt and nats-server for the Mac (darwin/arm64) and the devbox (linux/arm64) from this checkout.
cd /Users/jer/exagit/rosettaTests/work/servicetalk
mkdir -p ssh-cluster/build
env CGO_ENABLED=0 GOOS=darwin GOARCH=arm64 go build -trimpath -o ssh-cluster/build/smt-darwin-arm64 .
if [eq [last-exit-code] 0] { puts "built" } else { exit 1 }
env CGO_ENABLED=0 GOOS=linux GOARCH=arm64 go build -trimpath -o ssh-cluster/build/smt-linux-arm64 .
if [eq [last-exit-code] 0] { puts "built" } else { exit 1 }
env CGO_ENABLED=0 GOOS=darwin GOARCH=arm64 go build -trimpath -o ssh-cluster/build/nats-server-darwin-arm64 github.com/nats-io/nats-server/v2
if [eq [last-exit-code] 0] { puts "built" } else { exit 1 }
env CGO_ENABLED=0 GOOS=linux GOARCH=arm64 go build -trimpath -o ssh-cluster/build/nats-server-linux-arm64 github.com/nats-io/nats-server/v2
if [eq [last-exit-code] 0] { puts "built" } else { exit 1 }
ls -la ssh-cluster/build
