| remote before after |
remote := STRemoteObject at:
    (Smalltalk os environment at: 'ST_URL' ifAbsent: [ 'http://127.0.0.1:19082' ]).
before := remote value.
after := remote addTwice: 3.
Stdio stdout
    nextPutAll: (STONJSON toString: (Dictionary newFrom: {
        'before' -> before. 'after' -> after. 'expected' -> (before + 6) }));
    lf.
after = (before + 6) ifFalse: [ self error: 'Unexpected remote result' ].
