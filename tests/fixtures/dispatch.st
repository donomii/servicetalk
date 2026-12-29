"Test-only synchronous boundary. Routing, dispatch, invocation and JSON responses
 remain inherited from the unchanged STService. No listener or mailbox is started."
STService subclass: #STDispatchService
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!

!STDispatchService methodsFor: 'test boundary'!
enqueue: selector arguments: arguments
    ^ self invoke: selector arguments: arguments
!
replyTo: target method: verb body: body
    | request response |
    request := ZnRequest method: verb url: target.
    body ifNotNil: [ request entity: (ZnEntity json: body) ].
    response := self handleRequest: request.
    ^ { response code. STONJSON fromString: response contents }
! !

Object subclass: #STDispatchFaults
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!

!STDispatchFaults methodsFor: 'test messages'!
ok
    ^ 'ok'
!
remote
    STRemoteError signal: 'peer offline'
!
storage
    STStorageError signal: 'journal unavailable'
!
local
    self error: 'invalid operation'
!
unencodable
    ^ Object new
! !
