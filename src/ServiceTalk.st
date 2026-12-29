"ServiceTalk: Smalltalk messages crossing process boundaries over HTTP."

Error subclass: #STRemoteError
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk'!

ProtoObject subclass: #STRemoteObject
    instanceVariableNames: 'endpoint'
    classVariableNames: ''
    package: 'ServiceTalk'!

Object subclass: #STService
    instanceVariableNames: 'receiver selectors server mailbox worker'
    classVariableNames: ''
    package: 'ServiceTalk'!

Object subclass: #STCounter
    instanceVariableNames: 'total'
    classVariableNames: ''
    package: 'ServiceTalk'!

Object subclass: #STCounterFacade
    instanceVariableNames: 'counter'
    classVariableNames: ''
    package: 'ServiceTalk'!

Object subclass: #STInventory
    instanceVariableNames: 'products reservations'
    classVariableNames: ''
    package: 'ServiceTalk'!

!STRemoteObject class methodsFor: 'instance creation'!
at: aUrl
    ^ self new endpoint: aUrl
! !

!STRemoteObject methodsFor: 'initialization'!
endpoint: aUrl
    endpoint := aUrl
! !

!STRemoteObject methodsFor: 'messaging'!
doesNotUnderstand: aMessage
    ^ self send: aMessage selector withArguments: aMessage arguments
!
send: aSelector withArguments: arguments
    | client reply payload |
    payload := Dictionary newFrom: {
        'selector' -> aSelector asString. 'arguments' -> arguments }.
    client := ZnClient new
        url: endpoint , '/messages';
        timeout: 2;
        numberOfRetries: 0;
        followRedirects: false;
        entity: (ZnEntity json: (STONJSON toString: payload));
        yourself.
    [
        [ client post ]
            on: Error
            do: [ :error | STRemoteError signal: error messageText ].
        reply := STONJSON fromString: client contents.
        client response code = 200 ifFalse: [
            STRemoteError signal: (reply at: 'error') ].
        ^ reply at: 'result'
    ] ensure: [ client close ]
! !

!STService class methodsFor: 'instance creation'!
on: anObject exports: exportedSelectors port: port
    ^ self new
        receiver: anObject exports: exportedSelectors;
        startOn: port;
        yourself
! !

!STService methodsFor: 'lifecycle'!
receiver: anObject exports: exportedSelectors
    receiver := anObject.
    selectors := exportedSelectors
!
startOn: port
    mailbox := SharedQueue new.
    worker := [ [ true ] whileTrue: [ mailbox next value ] ]
        forkAt: Processor userBackgroundPriority.
    server := ZnServer on: port.
    server bindingAddress: #[127 0 0 1]; delegate: self.
    [ server start ] on: Error do: [ :error |
        worker terminate.
        error pass ]
!
stop
    server ifNotNil: [ server stop ].
    worker ifNotNil: [ worker terminate ]
! !

!STService methodsFor: 'http'!
handleRequest: request
    request uri path = 'health' ifTrue: [
        request method = #GET ifFalse: [ ^ self error: 'Use GET' status: 405 ].
        ^ self json: (Dictionary newFrom: { 'status' -> 'ok' }) status: 200 ].
    request uri path = 'capabilities' ifTrue: [
        request method = #GET ifFalse: [ ^ self error: 'Use GET' status: 405 ].
        ^ self json: self capabilities status: 200 ].
    request uri path = 'messages' ifFalse: [
        ^ self error: 'Unknown endpoint' status: 404 ].
    request method = #POST ifFalse: [ ^ self error: 'Use POST' status: 405 ].
    request hasEntity ifFalse: [ ^ self error: 'JSON body required' status: 400 ].
    request contents size > 4096 ifTrue: [
        ^ self error: 'Message too large' status: 413 ].
    ^ [ self dispatch: (STONJSON fromString: request contents) ]
        on: Error
        do: [ :error | self error: 'Invalid JSON message' status: 400 ]
!
capabilities
    ^ Dictionary newFrom: {
        'messages' -> (selectors collect: [ :selector |
            Dictionary newFrom: {
                'selector' -> selector asString. 'arity' -> selector numArgs } ]) }
!
dispatch: message
    | name arguments selector |
    (message isKindOf: Dictionary) ifFalse: [
        ^ self error: 'Expected a JSON object' status: 400 ].
    name := message at: 'selector' ifAbsent: [ nil ].
    arguments := message at: 'arguments' ifAbsent: [ nil ].
    (name isString and: [ arguments isArray ]) ifFalse: [
        ^ self error: 'Expected selector string and arguments array' status: 400 ].
    selector := selectors detect: [ :each | each asString = name ]
        ifNone: [ ^ self error: 'Message not exported' status: 404 ].
    selector numArgs = arguments size ifFalse: [
        ^ self error: 'Wrong argument count' status: 400 ].
    ^ self enqueue: selector arguments: arguments
!
enqueue: selector arguments: arguments
    | done response |
    done := Semaphore new.
    mailbox nextPut: [
        [ response := self invoke: selector arguments: arguments ]
            ensure: [ done signal ] ].
    done wait.
    ^ response
!
invoke: selector arguments: arguments
    ^ [
        [ self json: (Dictionary newFrom: {
            'result' -> (receiver perform: selector withArguments: arguments) })
            status: 200 ]
            on: STRemoteError
            do: [ :error | self error: error messageText status: 502 ]
    ] on: Error do: [ :error | self error: error messageText status: 422 ]
!
json: object status: code
    ^ (ZnResponse ok: (ZnEntity json: (STONJSON toString: object)))
        statusLine: (ZnStatusLine code: code);
        yourself
!
error: text status: code
    ^ self json: (Dictionary newFrom: { 'error' -> text }) status: code
! !

!STCounter methodsFor: 'initialization'!
initialize
    super initialize.
    total := 0
! !

!STCounter methodsFor: 'messages'!
value
    ^ total
!
add: amount
    (amount isInteger and: [ amount between: 0 and: 1000000 ]) ifFalse: [
        self error: 'Amount must be an integer from 0 to 1000000' ].
    total := total + amount.
    ^ total
! !

!STCounterFacade class methodsFor: 'instance creation'!
at: aUrl
    ^ self new counter: (STRemoteObject at: aUrl)
! !

!STCounterFacade methodsFor: 'initialization'!
counter: aRemoteCounter
    counter := aRemoteCounter
! !

!STCounterFacade methodsFor: 'messages'!
value
    ^ counter value
!
addTwice: amount
    counter add: amount.
    ^ counter add: amount
! !

!STInventory methodsFor: 'initialization'!
initialize
    super initialize.
    products := Dictionary newFrom: {
        'notebook' -> (Dictionary newFrom: {
            'sku' -> 'notebook'. 'name' -> 'Notebook'. 'available' -> 10 }).
        'pen' -> (Dictionary newFrom: {
            'sku' -> 'pen'. 'name' -> 'Pen'. 'available' -> 25 }) }.
    reservations := Dictionary new
! !

!STInventory methodsFor: 'validation'!
validateId: reservationId
    (reservationId isString and: [ reservationId size between: 1 and: 100 ])
        ifFalse: [ self error: 'Reservation ID must be a string of 1..100 characters' ]
! !

!STInventory methodsFor: 'messages'!
catalog
    ^ (products keys sorted collect: [ :sku | (products at: sku) copy ]) asArray
!
reservation: reservationId
    self validateId: reservationId.
    ^ (reservations at: reservationId ifAbsent: [ ^ nil ]) copy
!
reserve: sku quantity: quantity withId: reservationId
    | product existing available status reservation |
    self validateId: reservationId.
    sku isString ifFalse: [ self error: 'SKU must be a string' ].
    (quantity isInteger and: [ quantity between: 1 and: 1000000 ])
        ifFalse: [ self error: 'Quantity must be an integer from 1 to 1000000' ].
    product := products at: sku ifAbsent: [ self error: 'Unknown SKU' ].
    existing := reservations at: reservationId ifAbsent: [ nil ].
    existing ifNotNil: [
        ((existing at: 'sku') = sku and: [ (existing at: 'quantity') = quantity ])
            ifFalse: [ self error: 'Reservation ID already used for different items' ].
        ^ existing copy ].
    available := product at: 'available'.
    status := available >= quantity
        ifTrue: [ 'reserved' ]
        ifFalse: [ 'outOfStock' ].
    reservation := Dictionary newFrom: {
        'id' -> reservationId. 'sku' -> sku.
        'quantity' -> quantity. 'status' -> status }.
    status = 'reserved' ifTrue: [ product at: 'available' put: available - quantity ].
    reservations at: reservationId put: reservation.
    ^ reservation copy
! !
