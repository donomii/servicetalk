#!/usr/bin/env xsh
# Start NATS, coordinator and a worker on the Mac, the SSH tunnel, then the devbox NATS leaf (screen smt-nats) and worker (screen smt-worker); wait for both workers to register.
cd /Users/jer/exagit/rosettaTests/work/servicetalk/ssh-cluster
python3 smtnode.py up
