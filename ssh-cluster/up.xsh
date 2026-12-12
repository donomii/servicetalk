#!/usr/bin/env xsh
# Start the broker, coordinator and a worker on the Mac, the SSH tunnel, then the devbox broker (screen smt-broker, linked to the Mac broker) and worker (screen smt-worker); wait for both workers to register.
cd /Users/jer/exagit/rosettaTests/work/servicetalk/ssh-cluster
python3 smtnode.py up
