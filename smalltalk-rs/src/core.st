"Original smalltalk-rs core subset. No third-party implementation is embedded.
 Dictionary uses linear association lookup; iteration order is not a contract."
Object subclass: #DynamicVariable
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!

Object subclass: #Process
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #ProcessorScheduler
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #Semaphore
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #SharedQueue
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!

!ProcessorScheduler methodsFor: 'priorities'!
userBackgroundPriority
    ^ 30
!
userSchedulingPriority
    ^ 40
!
activePriority
    ^ self activeProcess priority
! !

!BlockClosure methodsFor: 'processes'!
fork
    ^ self forkAt: Processor activePriority
! !

!Semaphore class methodsFor: 'creation'!
forMutualExclusion
    ^ self new signal; yourself
! !

Object subclass: #STONJSON
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!

Object subclass: #STHost
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #SmalltalkImage
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #OSPlatform
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #Stdio
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #STOutput
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #FileReference
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #Delay
    instanceVariableNames: 'milliseconds'
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!

!SmalltalkImage methodsFor: 'host'!
os
    ^ OSPlatform new
! !
!OSPlatform methodsFor: 'host'!
environment
    ^ STHost environment
! !
!Stdio class methodsFor: 'host'!
stdout
    ^ STHost stdout
!
stderr
    ^ STHost stderr
! !
!String methodsFor: 'host conversion'!
asInteger
    ^ STHost integer: self
!
asFileReference
    ^ STHost fileReference: self
! !

!String class methodsFor: 'formatting'!
lf
    ^ '
'
! !

Object subclass: #File
    instanceVariableNames: 'reference'
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #STBinaryFileStream
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #OrderedCollection
    instanceVariableNames: 'items'
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!

!File class methodsFor: 'creation'!
named: name
    ^ self new reference: name asFileReference
! !
!File methodsFor: 'streams'!
reference: aReference
    reference := aReference
!
writeStreamDo: block
    | stream |
    stream := reference binaryWriteStream.
    ^ [ block value: stream ] ensure: [ stream close ]
! !
!OrderedCollection methodsFor: 'initialization'!
initialize
    super initialize.
    items := #()
! !
!OrderedCollection methodsFor: 'accessing'!
add: value
    | grown |
    grown := Array new: items size + 1.
    items withIndexDo: [ :each :index | grown at: index put: each ].
    grown at: grown size put: value.
    items := grown.
    ^ value
!
size
    ^ items size
!
asArray
    ^ items copy
!
do: block
    items do: block
! !
!Delay class methodsFor: 'creation'!
forMilliseconds: amount
    ^ self new milliseconds: amount
! !
!Delay methodsFor: 'waiting'!
milliseconds: amount
    milliseconds := amount
!
wait
    STHost sleepMilliseconds: milliseconds
! !

Object subclass: #STHttpListener
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #STHttpConnection
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #ZnServer
    instanceVariableNames: 'port maximum delegate transport acceptor handlers running'
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!

!ZnServer class methodsFor: 'creation'!
on: number
    ^ self new port: number
! !
!ZnServer methodsFor: 'configuration'!
initialize
    super initialize.
    maximum := 64.
    running := false
!
port: number
    port := number
!
bindingAddress: bytes
    bytes = #[127 0 0 1] ifFalse: [ self error: 'Only IPv4 loopback binding is supported' ]
!
maximumNumberOfConcurrentConnections: count
    (count isInteger and: [ count between: 1 and: 64 ])
        ifFalse: [ self error: 'Connection limit must be 1..64' ].
    maximum := count
!
delegate: object
    delegate := object
! !
!ZnServer methodsFor: 'lifecycle'!
start
    running ifTrue: [ ^ self ].
    [
        transport := STHttpTransport listenOn: port maximum: maximum.
        handlers := Array new: maximum.
        running := true.
        acceptor := [ [ running ] whileTrue: [
            | connection slot |
            connection := transport accept.
            connection ifNotNil: [
                slot := self freeHandlerSlot.
                slot ifNil: [ connection close ] ifNotNil: [
                    handlers at: slot put: ([ self serveConnection: connection ]
                        forkAt: Processor userSchedulingPriority) ] ] ] ]
            forkAt: Processor userBackgroundPriority
    ] on: Error do: [ :error | self stop. error pass ]
!
stop
    running := false.
    transport ifNotNil: [ transport close ].
    acceptor ifNotNil: [ acceptor terminate. acceptor := nil ].
    handlers ifNotNil: [
        handlers do: [ :process | process ifNotNil: [ process terminate ] ].
        handlers := nil ]
!
freeHandlerSlot
    1 to: handlers size do: [ :index |
        ((handlers at: index) isNil or: [ (handlers at: index) isTerminated ])
            ifTrue: [ ^ index ] ].
    ^ nil
!
serveConnection: connection
    [
        [ | request |
          request := connection request.
          request ifNotNil: [ connection respond: (delegate handleRequest: request) ] ]
            on: Error do: [ :error | [ connection fail ] on: Error do: [ :ignored | nil ] ]
    ] ensure: [ connection close ]
! !

Object subclass: #STHttpTransport
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #ZnClient
    instanceVariableNames: 'url timeout entity response'
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #ZnEntity
    instanceVariableNames: 'contents'
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #ZnMessage
    instanceVariableNames: 'entity'
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
ZnMessage subclass: #ZnResponse
    instanceVariableNames: 'statusLine'
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
ZnMessage subclass: #ZnRequest
    instanceVariableNames: 'method uri'
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #ZnStatusLine
    instanceVariableNames: 'code'
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #ZnUrl
    instanceVariableNames: 'path'
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!

!ZnClient methodsFor: 'configuration'!
initialize
    super initialize.
    timeout := 2
!
url: address
    url := address
!
timeout: seconds
    timeout := seconds
!
numberOfRetries: count
    count = 0 ifFalse: [ self error: 'HTTP retries are unsupported' ]
!
followRedirects: enabled
    enabled == false ifFalse: [ self error: 'HTTP redirects are unsupported' ]
!
entity: anEntity
    entity := anEntity
! !

!ZnClient methodsFor: 'requests'!
get
    response := STHttpTransport get: url timeout: timeout.
    ^ response contents
!
post
    response := STHttpTransport post: url body: entity contents timeout: timeout.
    ^ response contents
!
contents
    ^ response contents
!
response
    ^ response
!
close
    "Each native request owns and closes its connection, including on failure."
! !

!ZnEntity class methodsFor: 'creation'!
json: text
    ^ self new contents: text
! !

!ZnEntity methodsFor: 'accessing'!
contents: text
    contents := text
!
contents
    ^ contents
! !

!ZnResponse class methodsFor: 'creation'!
code: status contents: text
    ^ self new code: status contents: text
!
ok: anEntity
    ^ self new
        statusLine: (ZnStatusLine code: 200);
        entity: anEntity;
        yourself
! !

!ZnResponse methodsFor: 'accessing'!
code: status contents: text
    self statusLine: (ZnStatusLine code: status).
    self entity: (ZnEntity json: text)
!
statusLine: line
    statusLine := line
!
statusLine
    ^ statusLine
!
code
    ^ statusLine code
! !

!ZnMessage methodsFor: 'accessing'!
entity: anEntity
    entity := anEntity
!
entity
    ^ entity
!
hasEntity
    ^ entity notNil
!
contents
    ^ entity ifNotNil: [ entity contents ]
! !

!ZnStatusLine class methodsFor: 'creation'!
code: status
    ^ self new code: status
! !

!ZnStatusLine methodsFor: 'accessing'!
code: status
    code := status
!
code
    ^ code
! !

!ZnUrl class methodsFor: 'creation'!
fromString: target
    "Only bounded HTTP origin-form targets are supported."
    ^ self new path: (STHttpTransport requestPath: target)
! !

!ZnUrl methodsFor: 'accessing'!
path: text
    path := text
!
path
    ^ path
!
asZnUrl
    ^ self
! !

!String methodsFor: 'http conversion'!
asZnUrl
    ^ ZnUrl fromString: self
! !

!ZnRequest class methodsFor: 'creation'!
method: verb url: target
    ^ self new method: verb; uri: target asZnUrl; yourself
!
get: target
    ^ self method: #GET url: target
!
post: target
    ^ self method: #POST url: target
! !

!ZnRequest methodsFor: 'accessing'!
method: verb
    method := verb
!
method
    ^ method
!
uri: address
    uri := address
!
uri
    ^ uri
! !

Object subclass: #Exception
    instanceVariableNames: 'messageText'
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Exception subclass: #Error
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!

!Exception class methodsFor: 'signaling'!
signal: text
    ^ self new messageText: text; signal
!
signal
    ^ self new signal
! !

!Exception methodsFor: 'accessing'!
messageText
    ^ messageText ifNil: [ '' ]
!
messageText: text
    messageText := text
!
signal: text
    self messageText: text.
    ^ self signal
! !

Object subclass: #Association
    instanceVariableNames: 'key value'
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!
Object subclass: #Dictionary
    instanceVariableNames: 'entries'
    classVariableNames: ''
    package: 'Smalltalk-RS-Core'!

!Object methodsFor: 'associations'!
caseOf: choices otherwise: absent
    choices do: [ :choice | (choice key value = self) ifTrue: [ ^ choice value value ] ].
    ^ absent value
!
-> aValue
    ^ Association new key: self value: aValue
!
~= other
    ^ (self = other) not
!
error: text
    ^ Error signal: text
! !

!Association methodsFor: 'accessing'!
key: aKey value: aValue
    key := aKey.
    value := aValue
!
key
    ^ key
!
value
    ^ value
!
value: aValue
    value := aValue
!
= other
    (other isKindOf: Association) ifFalse: [ ^ false ].
    ^ key = other key and: [ value = other value ]
! !

!Dictionary class methodsFor: 'instance creation'!
newFrom: associations
    | result |
    result := self new.
    associations do: [ :association |
        result at: association key put: association value ].
    ^ result
! !

!Dictionary methodsFor: 'initialization'!
initialize
    super initialize.
    entries := #()
! !

!Dictionary methodsFor: 'accessing'!
at: aKey ifAbsent: absent
    entries do: [ :association |
        aKey = association key ifTrue: [ ^ association value ] ].
    ^ absent value
!
at: aKey
    ^ self at: aKey ifAbsent: [ self error: 'Key not found' ]
!
at: aKey put: aValue
    | grown |
    entries do: [ :association |
        aKey = association key ifTrue: [
            association value: aValue.
            ^ aValue ] ].
    grown := Array new: entries size + 1.
    entries withIndexDo: [ :association :index | grown at: index put: association ].
    grown at: grown size put: aKey -> aValue.
    entries := grown.
    ^ aValue
!
includesKey: aKey
    self at: aKey ifAbsent: [ ^ false ].
    ^ true
!
at: aKey ifPresent: present
    ^ present value: (self at: aKey ifAbsent: [ ^ nil ])
!
size
    ^ entries size
!
isEmpty
    ^ entries isEmpty
!
isNotEmpty
    ^ entries isNotEmpty
!
keys
    ^ entries collect: [ :association | association key ]
!
values
    ^ entries collect: [ :association | association value ]
! !

!Dictionary methodsFor: 'enumerating'!
keysAndValuesDo: block
    entries do: [ :association | block value: association key value: association value ]
!
do: block
    entries do: [ :association | block value: association value ]
! !

!Dictionary methodsFor: 'copying and comparing'!
copy
    | result |
    result := self class new.
    self keysAndValuesDo: [ :aKey :aValue | result at: aKey put: aValue ].
    ^ result
!
= other
    (other isKindOf: Dictionary) ifFalse: [ ^ false ].
    self size = other size ifFalse: [ ^ false ].
    self keysAndValuesDo: [ :aKey :aValue |
        (other includesKey: aKey) ifFalse: [ ^ false ].
        aValue = (other at: aKey) ifFalse: [ ^ false ] ].
    ^ true
! !

!Array methodsFor: 'converting and searching'!
asArray
    ^ self
!
includes: item
    self do: [ :each | item = each ifTrue: [ ^ true ] ].
    ^ false
!
detect: predicate ifNone: absent
    self do: [ :each | (predicate value: each) ifTrue: [ ^ each ] ].
    ^ absent value
!
select: predicate
    | selected count result |
    selected := Array new: self size.
    count := 0.
    self do: [ :each | (predicate value: each) ifTrue: [
        count := count + 1.
        selected at: count put: each ] ].
    result := Array new: count.
    1 to: count do: [ :index | result at: index put: (selected at: index) ].
    ^ result
!
sorted
    ^ self sorted: [ :left :right | left <= right ]
!
sorted: precedes
    | result index item moving |
    result := self copy.
    2 to: result size do: [ :position |
        item := result at: position.
        index := position.
        moving := true.
        [ index > 1 and: [ moving ] ] whileTrue: [
            (precedes value: (result at: index - 1) value: item)
                ifTrue: [ moving := false ]
                ifFalse: [
                    result at: index put: (result at: index - 1).
                    index := index - 1 ] ].
        result at: index put: item ].
    ^ result
! !
