#!/usr/bin/env xsh
# Stop only the devbox worker (screen smt-worker), leaving the Mac side and the tunnel running.
ssh -o BatchMode=yes devbox screen -S smt-worker -X quit
ssh -o BatchMode=yes devbox screen -ls smt-worker
