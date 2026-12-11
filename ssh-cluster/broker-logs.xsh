#!/usr/bin/env xsh
# Show the broker log lines (not trace lines) on the Mac and the devbox.
grep -v " trace " /Users/jer/exagit/rosettaTests/work/servicetalk/ssh-cluster/logs/broker.log
ssh -o BatchMode=yes devbox grep -v -e .trace. /home/ubuntu/servicetalk-ssh/logs/broker.log
puts "logs done"
