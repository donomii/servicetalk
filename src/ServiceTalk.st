"ServiceTalk: Smalltalk messages crossing process boundaries over HTTP."

Error subclass: #STRemoteError
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk'!

Error subclass: #STStorageError
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk'!

ProtoObject subclass: #STRemoteObject
    instanceVariableNames: 'endpoint'
    classVariableNames: ''
    package: 'ServiceTalk'!

Object subclass: #STService
    instanceVariableNames: 'receiver selectors server mailbox worker admission outstanding identity dependency requestSequence requestPrefix'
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
    instanceVariableNames: 'products reservations journal'
    classVariableNames: ''
    package: 'ServiceTalk'!

Object subclass: #STOrders
    instanceVariableNames: 'inventory orders journal'
    classVariableNames: ''
    package: 'ServiceTalk'!

Object subclass: #STJournal
    instanceVariableNames: 'directory sequence failed recordKey'
    classVariableNames: ''
    package: 'ServiceTalk'!

DynamicVariable subclass: #STRequestContext
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk'!

Object subclass: #STDiagnostics
    instanceVariableNames: ''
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
    | client reply payload context status |
    payload := Dictionary newFrom: {
        'selector' -> aSelector asString. 'arguments' -> arguments }.
    context := STRequestContext value.
    context ifNotNil: [ payload at: 'requestId' put: (context at: 'requestId') ].
    status := 0.
    client := ZnClient new
        url: endpoint , '/messages';
        timeout: 2;
        numberOfRetries: 0;
        followRedirects: false;
        entity: (ZnEntity json: (STONJSON toString: payload));
        yourself.
    [
        STDiagnostics event: 'remote.started' selector: aSelector peer: endpoint status: 0.
        [ client post ]
            on: Error
            do: [ :error | STRemoteError signal: error messageText ].
        status := client response code.
        reply := STONJSON fromString: client contents.
        client response code = 200 ifFalse: [
            STRemoteError signal: (reply at: 'error') ].
        ^ reply at: 'result'
    ] ensure: [
        client close.
        STDiagnostics event: 'remote.finished' selector: aSelector peer: endpoint status: status ]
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
    selectors := exportedSelectors.
    identity := Dictionary newFrom: { 'name' -> 'service'. 'role' -> 'custom'. 'url' -> nil }.
    requestSequence := 0.
    requestPrefix := 'local-'.
    dependency := nil
!
identifyAs: name role: role dependency: peerUrl
    identity at: 'name' put: name; at: 'role' put: role.
    dependency := peerUrl
!
startOn: port
    requestPrefix := 'local-' , port asString , '-'.
    identity at: 'url' put: 'http://127.0.0.1:' , port asString.
    mailbox := SharedQueue new.
    admission := Semaphore forMutualExclusion.
    outstanding := 0.
    worker := [ [ true ] whileTrue: [ mailbox next value ] ]
        forkAt: Processor userBackgroundPriority.
    server := ZnServer on: port.
    server bindingAddress: #[127 0 0 1];
        maximumNumberOfConcurrentConnections: 64;
        delegate: self.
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
    request uri path = 'status' ifTrue: [
        request method = #GET ifFalse: [ ^ self error: 'Use GET' status: 405 ].
        ^ self json: self status status: 200 ].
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
    | name arguments selector requestId context response |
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
    requestId := message at: 'requestId' ifAbsent: [ self nextRequestId ].
    (STDiagnostics validRequestId: requestId) ifFalse: [
        ^ self error: 'requestId must be 1..64 ASCII letters, digits, dots, underscores or hyphens' status: 400 ].
    context := identity copy.
    context at: 'requestId' put: requestId.
    ^ STRequestContext value: context during: [
        STDiagnostics event: 'message.received' selector: selector peer: nil status: 0.
        response := self enqueue: selector arguments: arguments.
        STDiagnostics event: 'message.reply' selector: selector peer: nil status: response code.
        response ]
!
enqueue: selector arguments: arguments
    | done response state cancelled context |
    context := STRequestContext value.
    done := Semaphore new.
    state := #queued.
    (admission critical: [
        outstanding >= 32
            ifTrue: [ false ]
            ifFalse: [
                outstanding := outstanding + 1.
                mailbox nextPut: [
                    [ (admission critical: [
                        state = #queued
                            ifTrue: [ state := #running. true ]
                            ifFalse: [ false ] ]) ifTrue: [
                                STRequestContext value: context during: [
                                    STDiagnostics event: 'message.started' selector: selector peer: nil status: 0.
                                    response := self invoke: selector arguments: arguments.
                                    STDiagnostics event: 'message.finished' selector: selector peer: nil status: response code ] ] ]
                        ensure: [
                            admission critical: [
                                state := #finished.
                                outstanding := outstanding - 1 ].
                            done signal ] ].
                true ] ]) ifFalse: [
        ^ self error: 'Service busy; retry later' status: 503 ].
    (done waitTimeoutMilliseconds: self queueWaitMilliseconds) ifTrue: [
        cancelled := admission critical: [
            state = #queued
                ifTrue: [ state := #cancelled. true ]
                ifFalse: [ false ] ].
        cancelled ifTrue: [
            ^ self error: 'Queue wait expired; message not executed; retry later' status: 503 ].
        done wait ].
    ^ response
!
queueWaitMilliseconds
    "Only queued work can expire. Running work retains its slot until completion."
    ^ 1000
!
nextRequestId
    | next |
    next := [ requestSequence := requestSequence + 1. requestSequence ].
    ^ requestPrefix , (admission isNil ifTrue: [ next value ] ifFalse: [ admission critical: next ]) asString
!
invoke: selector arguments: arguments
    ^ [
        [ [ self json: (Dictionary newFrom: {
            'result' -> (receiver perform: selector withArguments: arguments) })
            status: 200 ]
            on: STRemoteError
            do: [ :error | self error: error messageText status: 502 ] ]
            on: STStorageError
            do: [ :error | self error: error messageText status: 503 ]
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

!STDiagnostics class methodsFor: 'correlation'!
validRequestId: value
    | character |
    (value isString and: [ value size between: 1 and: 64 ]) ifFalse: [ ^ false ].
    1 to: value size do: [ :index |
        character := (value at: index) asString.
        ((character >= 'a' and: [ character <= 'z' ]) or: [
            (character >= 'A' and: [ character <= 'Z' ]) or: [
                (character >= '0' and: [ character <= '9' ]) or: [
                    #('.' '_' '-') includes: character ] ] ]) ifFalse: [ ^ false ] ].
    ^ true
!
event: event selector: selector peer: peer status: status
    | context record |
    context := STRequestContext value.
    context ifNil: [ ^ self ].
    [
        record := Dictionary newFrom: {
            'event' -> event. 'requestId' -> (context at: 'requestId').
            'service' -> (context at: 'name'). 'url' -> (context at: 'url').
            'selector' -> selector asString. 'peer' -> peer. 'status' -> status }.
        Stdio stderr nextPutAll: ((STONJSON toString: record) , String lf) utf8Encoded; flush
    ] on: Error do: [ :error | nil ]
! !

!STService methodsFor: 'inspection'!
status
    | peer count |
    peer := self dependencyStatus.
    count := admission isNil
        ifTrue: [ 0 ]
        ifFalse: [ admission critical: [ outstanding ] ].
    ^ Dictionary newFrom: {
        'service' -> identity copy.
        'ready' -> (peer isNil or: [ peer at: 'ready' ]).
        'dependency' -> peer.
        'mailbox' -> (Dictionary newFrom: {
            'outstanding' -> count. 'capacity' -> 32.
            'queueWaitMilliseconds' -> self queueWaitMilliseconds }) }
!
dependencyStatus
    | client healthy |
    dependency ifNil: [ ^ nil ].
    healthy := false.
    [ [
        client := ZnClient new.
        client timeout: 1; numberOfRetries: 0; followRedirects: false;
            url: dependency , '/health'; get.
        healthy := client response code = 200
    ] on: Error do: [ :error | healthy := false ] ]
        ensure: [ client ifNotNil: [ client close ] ].
    ^ Dictionary newFrom: { 'url' -> dependency. 'ready' -> healthy }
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

!STInventory methodsFor: 'persistence'!
restoreFrom: directoryName
    | restored actual |
    restored := STJournal at: directoryName key: 'reservation'.
    restored records do: [ :expected |
        (reservations includesKey: (expected at: 'id'))
            ifTrue: [ self error: 'Duplicate inventory journal ID' ].
        actual := self reserve: (expected at: 'sku') quantity: (expected at: 'quantity') withId: (expected at: 'id').
        actual = expected ifFalse: [ self error: 'Inventory journal outcome is inconsistent' ] ].
    journal := restored
!
persist: reservation
    journal ifNotNil: [ journal append: reservation ]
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
    self persist: reservation.
    status = 'reserved' ifTrue: [ product at: 'available' put: available - quantity ].
    reservations at: reservationId put: reservation.
    ^ reservation copy
! !

!STOrders class methodsFor: 'instance creation'!
at: inventoryUrl
    ^ self new inventory: (STRemoteObject at: inventoryUrl)
! !

!STOrders methodsFor: 'initialization'!
initialize
    super initialize.
    orders := Dictionary new
!
inventory: aRemoteInventory
    inventory := aRemoteInventory
! !

!STOrders methodsFor: 'validation'!
validateId: orderId
    (orderId isString and: [ orderId size between: 1 and: 100 ])
        ifFalse: [ self error: 'Order ID must be a string of 1..100 characters' ]
!
validateSku: sku quantity: quantity withId: orderId
    self validateId: orderId.
    (sku isString and: [ sku isNotEmpty ]) ifFalse: [ self error: 'SKU must be a nonempty string' ].
    (quantity isInteger and: [ quantity between: 1 and: 1000000 ])
        ifFalse: [ self error: 'Quantity must be an integer from 1 to 1000000' ]
!
validateRecord: order
    | status |
    (order isKindOf: Dictionary) ifFalse: [ self error: 'Invalid order journal record' ].
    self validateSku: (order at: 'sku') quantity: (order at: 'quantity') withId: (order at: 'id').
    status := order at: 'status'.
    ((#('pending' 'confirmed') includes: status) and: [ order size = 4 ]) ifTrue: [ ^ self ].
    (status = 'rejected' and: [ order size = 5 and: [ (order at: 'reason') = 'outOfStock' ] ])
        ifFalse: [ self error: 'Invalid order journal outcome' ]
! !

!STOrders methodsFor: 'persistence'!
restoreFrom: directoryName
    | restored existing |
    restored := STJournal at: directoryName key: 'order'.
    restored records do: [ :order |
        self validateRecord: order.
        existing := orders at: (order at: 'id') ifAbsent: [ nil ].
        existing ifNotNil: [
            ((existing at: 'status') = 'pending'
                and: [ (order at: 'status') ~= 'pending'
                and: [ (existing at: 'sku') = (order at: 'sku')
                and: [ (existing at: 'quantity') = (order at: 'quantity') ] ] ])
                ifFalse: [ self error: 'Invalid order journal transition' ] ].
        orders at: (order at: 'id') put: order ].
    journal := restored
! !

!STOrders methodsFor: 'messages'!
catalog
    ^ inventory catalog
!
order: orderId
    self validateId: orderId.
    ^ (orders at: orderId ifAbsent: [ ^ nil ]) copy
!
pendingOrders
    ^ ((orders keys sorted select: [ :id | ((orders at: id) at: 'status') = 'pending' ])
        collect: [ :id | (orders at: id) copy ]) asArray
!
recover: orderId
    | order |
    self validateId: orderId.
    order := orders at: orderId ifAbsent: [ self error: 'Unknown order ID' ].
    ^ self place: (order at: 'sku') quantity: (order at: 'quantity') withId: orderId
!
place: sku quantity: quantity withId: orderId
    | existing reservation status order |
    self validateSku: sku quantity: quantity withId: orderId.
    existing := orders at: orderId ifAbsent: [ nil ].
    existing ifNotNil: [
        ((existing at: 'sku') = sku and: [ (existing at: 'quantity') = quantity ])
            ifFalse: [ self error: 'Order ID already used for different items' ].
        (existing at: 'status') ~= 'pending' ifTrue: [ ^ existing copy ] ].
    journal ifNotNil: [ journal checkWritable ].
    existing ifNil: [
        order := Dictionary newFrom: {
            'id' -> orderId. 'sku' -> sku. 'quantity' -> quantity. 'status' -> 'pending' }.
        journal ifNotNil: [ journal append: order ].
        orders at: orderId put: order ].
    reservation := inventory reserve: sku quantity: quantity withId: orderId.
    status := reservation at: 'status'.
    (#('reserved' 'outOfStock') includes: status)
        ifFalse: [ STRemoteError signal: 'Unexpected inventory outcome' ].
    order := Dictionary newFrom: {
        'id' -> orderId. 'sku' -> sku. 'quantity' -> quantity.
        'status' -> (status = 'reserved' ifTrue: [ 'confirmed' ] ifFalse: [ 'rejected' ]) }.
    status = 'outOfStock' ifTrue: [ order at: 'reason' put: 'outOfStock' ].
    journal ifNotNil: [ journal append: order ].
    orders at: orderId put: order.
    ^ order copy
! !

!STJournal class methodsFor: 'instance creation'!
at: directoryName key: aKey
    ^ self new directory: directoryName key: aKey
! !

!STJournal methodsFor: 'initialization'!
directory: directoryName key: aKey
    directory := directoryName asFileReference.
    recordKey := aKey.
    sequence := 0.
    failed := false
! !

!STJournal methodsFor: 'storage'!
records
    | files records record |
    files := (directory children select: [ :file | file extension = 'json' ])
        sorted: [ :left :right | left basenameWithoutExtension asInteger < right basenameWithoutExtension asInteger ].
    records := OrderedCollection new.
    files withIndexDo: [ :file :index |
        file basename = (index asString , '.json') ifFalse: [ self error: 'Journal sequence is incomplete' ].
        record := STONJSON fromString: file contents.
        ((record at: 'version') = 1 and: [ record size = 2 ])
            ifFalse: [ self error: 'Unsupported journal format' ].
        records add: (record at: recordKey) ].
    sequence := files size.
    ^ records
!
checkWritable
    failed ifTrue: [ STStorageError signal: 'Service storage unavailable; repair and restart' ]
!
append: record
    | pending basename payload |
    self checkWritable.
    [
        pending := directory / 'receipt.pending'.
        pending isFile ifTrue: [ pending delete ].
        payload := STONJSON toString: (Dictionary newFrom: {
            'version' -> 1. recordKey -> record }).
        (File named: pending fullName) writeStreamDo: [ :stream |
            stream nextPutAll: payload utf8Encoded; flush; sync ].
        basename := (sequence + 1) asString , '.json'.
        pending renameTo: basename.
        sequence := sequence + 1
    ] on: Error do: [ :error |
        failed := true.
        Stdio stderr nextPutAll: recordKey , ' storage: ' , error messageText; lf; flush.
        STStorageError signal: 'Service storage unavailable; repair and restart' ]
! !
