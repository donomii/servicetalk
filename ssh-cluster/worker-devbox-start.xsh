#!/usr/bin/env xsh
# Start the devbox worker again in screen smt-worker.
ssh -o BatchMode=yes devbox screen -dmS smt-worker -L -Logfile /home/ubuntu/servicetalk-ssh/logs/worker.log python3 /home/ubuntu/servicetalk-ssh/smtnode.py worker --where devbox
ssh -o BatchMode=yes devbox screen -ls smt-worker
