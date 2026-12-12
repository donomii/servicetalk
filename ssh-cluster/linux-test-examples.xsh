#!/usr/bin/env xsh
# Run TestRunnableExamplesCatalogAndIsolation verbosely on the devbox copy made by linux-tests.xsh.
ssh -o BatchMode=yes devbox env -C /home/ubuntu/servicetalk-ssh/src SMT_VERBOSE=1 ./smt.test -test.count=1 -test.v -test.run TestRunnableExamplesCatalogAndIsolation
