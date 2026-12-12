class MemoryHog [
    | data |
    fill: mb [ data := 'x' repeat: mb * 1048576. ^ data size ]
    fillRandom: mb from: macPath or: linuxPath [
        data := (macPath fileExists ifTrue: [ macPath ] ifFalse: [ linuxPath ]) readText repeat: mb // 64.
        ^ mb ]
    held [ ^ data size ]
    heldViaBlock [ ^ data isNil ifTrue: [ 0 ] ifFalse: [ data size ] ]
    os [ ^ ('/proc/version' fileExists) ifTrue: [ 'linux' ] ifFalse: [ 'darwin' ] ]
    worker [ ^ 'SMT_WORKER_ID' getenv ]
]
