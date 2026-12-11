class WhereAmI [
    | count |
    initialize [ count := 0 ]
    bump [ count := count + 1. ^ count ]
    os [ ^ ('/proc/version' fileExists) ifTrue: [ 'linux' ] ifFalse: [ 'darwin' ] ]
    worker [ ^ 'SMT_WORKER_ID' getenv ]
    home [ ^ 'HOME' getenv ]
    describe [ ^ self os , ' worker=' , (self worker) printString , ' home=' , self home ]
]
