"Original smalltalk-rs core subset. No third-party implementation is embedded.
 Dictionary uses linear association lookup; iteration order is not a contract."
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
