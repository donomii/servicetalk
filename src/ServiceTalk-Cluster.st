"Original cluster configuration policy shared by the native planning command.
 Service execution and supervision are separate from this validation step."
Object subclass: #STClusterConfiguration
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk-Cluster'!

!STClusterConfiguration class methodsFor: 'configuration'!
from: document baseDirectory: baseDirectory
    | services names ports normalized |
    ((document isKindOf: Dictionary) and: [ self keys: document match: #('services') ])
        ifFalse: [ self error: 'configuration must contain only a services array' ].
    services := document at: 'services'.
    (services isArray and: [ services isNotEmpty ])
        ifFalse: [ self error: 'services must be a nonempty array' ].
    names := Dictionary new.
    ports := Dictionary new.
    normalized := services collect: [ :service |
        self validate: service names: names ports: ports baseDirectory: baseDirectory ].
    normalized do: [ :service |
        service at: 'peer' ifPresent: [ :peer |
            (peer isString and: [ names includesKey: peer ])
                ifFalse: [ self error: (service at: 'name') , ': peer must name a configured service' ] ] ].
    ^ self dependencyOrder: normalized
!
keys: dictionary match: expected
    dictionary size = expected size ifFalse: [ ^ false ].
    expected do: [ :key | (dictionary includesKey: key) ifFalse: [ ^ false ] ].
    ^ true
!
validate: service names: names ports: ports baseDirectory: baseDirectory
    | role fields name port copy |
    (service isKindOf: Dictionary) ifFalse: [ self error: 'each service must be an object' ].
    role := service at: 'role' ifAbsent: [ nil ].
    fields := (#('facade' 'orders') includes: role)
        ifTrue: [ #('name' 'role' 'port' 'peer') ]
        ifFalse: [ #('name' 'role' 'port') ].
    copy := service copy.
    ((#('inventory' 'orders') includes: role) and: [ service includesKey: 'data_dir' ]) ifTrue: [
        | directory |
        directory := service at: 'data_dir'.
        (directory isString and: [ (STHost isBlank: directory) not ])
            ifFalse: [ self error: 'data_dir must be a nonempty path' ].
        copy at: 'data_dir' put: (STHost resolvePath: directory relativeTo: baseDirectory).
        fields := role = 'orders'
            ifTrue: [ #('name' 'role' 'port' 'peer' 'data_dir') ]
            ifFalse: [ #('name' 'role' 'port' 'data_dir') ] ].
    ((#('counter' 'facade' 'inventory' 'orders') includes: role)
        and: [ self keys: service match: fields ]) ifFalse: [
        self error: 'each service needs name, role and port; facade and orders also require peer' ].
    name := service at: 'name'.
    (self validName: name) ifFalse: [ self error: 'service names must match [a-z][a-z0-9-]*' ].
    (names includesKey: name) ifTrue: [ self error: 'duplicate service name: ' , name ].
    port := service at: 'port'.
    (port isInteger and: [ (port between: 1024 and: 65535) and: [ (ports includesKey: port) not ] ])
        ifFalse: [ self error: name , ': port must be unique and an integer in 1024..65535' ].
    names at: name put: true.
    ports at: port put: true.
    ^ copy
! !

!STClusterConfiguration class methodsFor: 'names'!
validName: name
    (name isString and: [ name isNotEmpty ]) ifFalse: [ ^ false ].
    (self character: (name at: 1) occursIn: 'abcdefghijklmnopqrstuvwxyz') ifFalse: [ ^ false ].
    1 to: name size do: [ :index |
        (self character: (name at: index) occursIn: 'abcdefghijklmnopqrstuvwxyz0123456789-')
            ifFalse: [ ^ false ] ].
    ^ true
!
character: character occursIn: text
    1 to: text size do: [ :index | (text at: index) = character ifTrue: [ ^ true ] ].
    ^ false
! !

!STClusterConfiguration class methodsFor: 'dependencies'!
dependencyOrder: services
    | ordered pending ready available |
    ordered := OrderedCollection new.
    pending := services.
    ready := Dictionary new.
    [ pending isNotEmpty ] whileTrue: [
        available := pending select: [ :service |
            (service includesKey: 'peer') not or: [ ready includesKey: (service at: 'peer') ] ].
        available isEmpty ifTrue: [ self error: 'service dependencies contain a cycle' ].
        available do: [ :service |
            ordered add: service.
            ready at: (service at: 'name') put: true ].
        pending := pending select: [ :service | (ready includesKey: (service at: 'name')) not ] ].
    ^ ordered asArray
! !

!STClusterConfiguration class methodsFor: 'readiness'!
isHealthy: url
    | client healthy |
    healthy := false.
    [ [
        client := ZnClient new.
        client timeout: 1; numberOfRetries: 0; followRedirects: false;
            url: url , '/health'; get.
        healthy := client response code = 200
    ] on: Error do: [ :error | healthy := false ] ]
        ensure: [ client ifNotNil: [ client close ] ].
    ^ healthy
! !
