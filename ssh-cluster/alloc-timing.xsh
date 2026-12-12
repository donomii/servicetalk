#!/usr/bin/env xsh
# Time building and reading 1 GB of random bytes in plain Python on the Mac and on the devbox, and show the Mac's compressor and swap use.
cd /Users/jer/exagit/rosettaTests/work/servicetalk/ssh-cluster
python3 tests/alloc_timing.py build/random-64m.bin
sysctl vm.compressor_bytes_used kern.memorystatus_level vm.swapusage
scp -q tests/alloc_timing.py devbox:/home/ubuntu/servicetalk-ssh/alloc_timing.py
ssh -o BatchMode=yes devbox python3 /home/ubuntu/servicetalk-ssh/alloc_timing.py /home/ubuntu/servicetalk-ssh/build/random-64m.bin
