"Exercise the unchanged STService invoke/error methods without Zinc transport."
STService subclass: #STErrorServiceProbe
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!
Object subclass: #STFailureProbe
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!

!STErrorServiceProbe methodsFor: 'testing'!
receiver: target
    receiver := target
!
json: payload status: code
    ^ {code. payload at: 'error' ifAbsent: [ payload at: 'result' ]}
! !

!STFailureProbe methodsFor: 'testing'!
happy
    ^ 7
!
remote
    STRemoteError signal: 'Upstream offline'
!
storage
    STStorageError signal: 'Storage unavailable'
!
local
    self error: 'Invalid request'
! !
