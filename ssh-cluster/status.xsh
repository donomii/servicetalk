#!/usr/bin/env xsh
# Which cluster processes are running on each machine, and the devbox screen sessions.
pgrep -fl smt-darwin-arm64
pgrep -fl nats-server-darwin-arm64
pgrep -fl "ssh -tt -o BatchMode=yes -o ExitOnForwardFailure=yes"
ssh -o BatchMode=yes devbox pgrep -fa smt-linux-arm64
ssh -o BatchMode=yes devbox pgrep -fa nats-server-linux-arm64
ssh -o BatchMode=yes devbox screen -ls smt-
puts "status done"
