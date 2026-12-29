"Test boundary: start the original service mailbox without a socket listener.
 enqueue:, invoke:, response serialization and stop remain inherited."
STService subclass: #STMailboxService
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!

!STMailboxService methodsFor: 'test boundary'!
startMailbox
    mailbox := SharedQueue new.
    admission := Semaphore forMutualExclusion.
    outstanding := 0.
    worker := [ [ true ] whileTrue: [ mailbox next value ] ]
        forkAt: Processor userBackgroundPriority
!
outstandingCount
    ^ outstanding
! !

STMailboxService subclass: #STGatedMailboxService
    instanceVariableNames: 'gate started'
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!

!STGatedMailboxService methodsFor: 'test gate'!
pauseOn: semaphore notify: notification
    gate := semaphore.
    started := notification
!
invoke: selector arguments: arguments
    | pause |
    gate ifNotNil: [
        pause := gate.
        gate := nil.
        started signal.
        pause wait ].
    ^ super invoke: selector arguments: arguments
! !

STGatedMailboxService subclass: #STDeadlineMailboxService
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!

!STDeadlineMailboxService methodsFor: 'test deadline'!
queueWaitMilliseconds
    ^ 30
! !

DynamicVariable subclass: #STOtherRequestContext
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!
