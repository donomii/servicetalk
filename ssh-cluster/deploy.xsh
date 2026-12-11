#!/usr/bin/env xsh
# Copy the linux runtime, NATS server, launcher and token to the devbox.  Nothing is opened on either machine.
# Binaries go to a .new name and are renamed into place: Linux refuses to overwrite an executable that is running.
cd /Users/jer/exagit/rosettaTests/work/servicetalk/ssh-cluster
python3 smtnode.py token
ssh -o BatchMode=yes devbox mkdir -p /home/ubuntu/servicetalk-ssh/build /home/ubuntu/servicetalk-ssh/logs
ssh -o BatchMode=yes devbox mkdir -p -m 700 /home/ubuntu/.config/servicetalk-ssh
scp -q smtnode.py cluster.json devbox:/home/ubuntu/servicetalk-ssh/
scp -q build/smt-linux-arm64 devbox:/home/ubuntu/servicetalk-ssh/build/smt-linux-arm64.new
ssh -o BatchMode=yes devbox mv -f /home/ubuntu/servicetalk-ssh/build/smt-linux-arm64.new /home/ubuntu/servicetalk-ssh/build/smt-linux-arm64
scp -q build/nats-server-linux-arm64 devbox:/home/ubuntu/servicetalk-ssh/build/nats-server-linux-arm64.new
ssh -o BatchMode=yes devbox mv -f /home/ubuntu/servicetalk-ssh/build/nats-server-linux-arm64.new /home/ubuntu/servicetalk-ssh/build/nats-server-linux-arm64
scp -q /Users/jer/.config/servicetalk-ssh/token devbox:/home/ubuntu/.config/servicetalk-ssh/token
ssh -o BatchMode=yes devbox chmod 600 /home/ubuntu/.config/servicetalk-ssh/token
ssh -o BatchMode=yes devbox ls -la /home/ubuntu/servicetalk-ssh/build
