#!/usr/bin/env xsh
# Cross-compile the Go test binary for linux/arm64 and run the whole suite on the devbox, from a copy of this source tree.
cd /Users/jer/exagit/rosettaTests/work/servicetalk
env CGO_ENABLED=0 GOOS=linux GOARCH=arm64 go test -c -o ssh-cluster/build/smt.test-linux-arm64 .
if [eq [last-exit-code] 0] { puts "test binary built" } else { exit 1 }
rsync -a --delete --exclude .git --exclude target --exclude ssh-cluster/build --exclude ssh-cluster/logs /Users/jer/exagit/rosettaTests/work/servicetalk/ devbox:/home/ubuntu/servicetalk-ssh/src/
scp -q ssh-cluster/build/smt.test-linux-arm64 devbox:/home/ubuntu/servicetalk-ssh/src/smt.test
ssh -o BatchMode=yes devbox env -C /home/ubuntu/servicetalk-ssh/src ./smt.test -test.count=1 -test.timeout=30m
