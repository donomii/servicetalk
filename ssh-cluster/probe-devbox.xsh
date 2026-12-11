#!/usr/bin/env xsh
# Read-only look at the devbox: OS, toolchains, any servicetalk copies, current listeners.
ssh -o BatchMode=yes -o ConnectTimeout=10 devbox uname -a
ssh -o BatchMode=yes devbox which go nats-server smt cc cargo
ssh -o BatchMode=yes devbox /usr/local/go/bin/go version
ssh -o BatchMode=yes devbox ls -d /home/ubuntu/servicetalk /home/ubuntu/servicetalk-ssh /home/ubuntu/rosettaTests
ssh -o BatchMode=yes devbox ss -ltn
ssh -o BatchMode=yes devbox grep -E -i "^(AllowTcpForwarding|GatewayPorts|AllowStreamLocalForwarding|StreamLocalBindUnlink)" /etc/ssh/sshd_config
ssh -o BatchMode=yes devbox sudo -n sshd -T
