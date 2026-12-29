"A local counter run on smalltalk-rs; HTTP services are a later migration stage."
| counter before after |
counter := STCounter new.
before := counter value.
counter add: 3.
after := counter add: 3.
{ before. after. counter value }
