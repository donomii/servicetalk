#!/usr/bin/env xsh
# Replace the cluster token on the Mac (smtnode.py token makes a new one when the file is gone) and copy it to the devbox.
# Run down.xsh first and up.xsh after: running processes keep the old token.
rm -f /Users/jer/.config/servicetalk-ssh/token
python3 /Users/jer/exagit/rosettaTests/work/servicetalk/ssh-cluster/smtnode.py token
scp -q /Users/jer/.config/servicetalk-ssh/token devbox:/home/ubuntu/.config/servicetalk-ssh/token
ssh -o BatchMode=yes devbox chmod 600 /home/ubuntu/.config/servicetalk-ssh/token
