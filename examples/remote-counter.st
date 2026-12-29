"Run against an existing counter service, using the original Smalltalk proxy."
| counter before after |
counter := STRemoteObject at: 'http://127.0.0.1:19081'.
before := counter value.
counter add: 3.
after := counter add: 3.
Dictionary newFrom: { 'before' -> before. 'after' -> after. 'value' -> counter value }
