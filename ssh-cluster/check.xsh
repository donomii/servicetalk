#!/usr/bin/env xsh
# Show that nothing the cluster runs listens beyond loopback on either machine, then the workers and the devbox worker's start lines.
cd /Users/jer/exagit/rosettaTests/work/servicetalk/ssh-cluster
python3 smtnode.py exposure
ssh -o BatchMode=yes devbox python3 /home/ubuntu/servicetalk-ssh/smtnode.py exposure
python3 smtnode.py get /metrics --brief
ssh -o BatchMode=yes devbox screen -ls smt-worker
ssh -o BatchMode=yes devbox grep -h no.listener /home/ubuntu/servicetalk-ssh/logs/worker.log
