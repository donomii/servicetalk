"Test-only gate: keep a real inventory invocation active while its mailbox fills."
STService subclass: #STGatedTestService
    instanceVariableNames: 'started'
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!

!STGatedTestService methodsFor: 'testing'!
invoke: selector arguments: arguments
    | gate |
    started ifNil: [ started := 0 ].
    started := started + 1.
    gate := (Smalltalk os environment at: 'ST_TEST_GATE') asFileReference.
    [ gate exists ] whileTrue: [ (Delay forMilliseconds: 5) wait ].
    ^ super invoke: selector arguments: arguments
!
handleRequest: request
    request uri path = 'test-outstanding' ifTrue: [
        ^ self json: (Dictionary newFrom: {
            'outstanding' -> (admission critical: [ outstanding ]).
            'started' -> (started ifNil: [ 0 ]) }) status: 200 ].
    ^ super handleRequest: request
!
queueWaitMilliseconds
    ^ (Smalltalk os environment at: 'ST_TEST_QUEUE_WAIT' ifAbsent: [ '1000' ]) asInteger
! !

| service |
service := STGatedTestService on: STInventory new
    exports: #(catalog reserve:quantity:withId: reservation:)
    port: (Smalltalk os environment at: 'ST_TEST_PORT') asInteger.
[ Semaphore new wait ] ensure: [ service stop ].
