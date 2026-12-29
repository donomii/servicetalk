"Test-only gate: keep a real inventory invocation active while its mailbox fills."
STService subclass: #STGatedTestService
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!

!STGatedTestService methodsFor: 'testing'!
invoke: selector arguments: arguments
    | gate |
    gate := (Smalltalk os environment at: 'ST_TEST_GATE') asFileReference.
    [ gate exists ] whileTrue: [ (Delay forMilliseconds: 5) wait ].
    ^ super invoke: selector arguments: arguments
!
handleRequest: request
    request uri path = 'test-outstanding' ifTrue: [
        ^ self json: (Dictionary newFrom: {
            'outstanding' -> (admission critical: [ outstanding ]) }) status: 200 ].
    ^ super handleRequest: request
! !

| service |
service := STGatedTestService on: STInventory new
    exports: #(catalog reserve:quantity:withId: reservation:)
    port: (Smalltalk os environment at: 'ST_TEST_PORT') asInteger.
[ Semaphore new wait ] ensure: [ service stop ].
