"Structural comparison oracle only. Parses source without installing or executing it."
Object subclass: #STSyntaxOracle
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!

!STSyntaxOracle class methodsFor: 'comparison'!
arrays: value
    value isString ifTrue: [ ^ value ].
    (value isKindOf: SequenceableCollection) ifTrue: [
        ^ value asArray collect: [ :each | self arrays: each ] ].
    ^ value
!
literal: value
    value isNil ifTrue: [ ^ { 'nil' } ].
    (value == true or: [ value == false ]) ifTrue: [ ^ { 'boolean'. value asString } ].
    value isInteger ifTrue: [ ^ { 'integer'. value asString } ].
    value isSymbol ifTrue: [ ^ { 'symbol'. value asString } ].
    value isString ifTrue: [ ^ { 'string'. value } ].
    value isCharacter ifTrue: [ ^ { 'character'. value asString } ].
    (value isKindOf: ByteArray) ifTrue: [ ^ { 'bytes'. value asArray collect: [ :byte | byte asString ] } ].
    value isArray ifTrue: [ ^ { 'literal-array'. value collect: [ :each | self literal: each ] } ].
    self error: 'Unsupported oracle literal'
!
node: node
    node isSequence ifTrue: [ ^ {
        'sequence'. node temporaries collect: [ :each | each name asString ].
        node statements collect: [ :each | self node: each ] } ].
    node isMethod ifTrue: [ ^ {
        'method'. node selector asString.
        node arguments collect: [ :each | each name asString ]. self node: node body } ].
    node isVariable ifTrue: [ ^ { 'variable'. node name asString } ].
    node isAssignment ifTrue: [ ^ { 'assign'. node variable name asString. self node: node value } ].
    node isReturn ifTrue: [ ^ { 'return'. self node: node value } ].
    node isCascade ifTrue: [ ^ { 'cascade'. self node: node receiver.
        node messages collect: [ :each | { each selector asString.
            each arguments collect: [ :argument | self node: argument ] } ] } ].
    node isMessage ifTrue: [ ^ { 'send'. self node: node receiver. node selector asString.
        node arguments collect: [ :each | self node: each ] } ].
    node isBlock ifTrue: [ ^ { 'block'. node arguments collect: [ :each | each name asString ].
        self node: node body } ].
    node isDynamicArray ifTrue: [ ^ { 'array'. node statements collect: [ :each | self node: each ] } ].
    node isLiteralNode ifTrue: [ ^ self literal: node value ].
    self error: 'Unsupported oracle node: ' , node class name
!
file: source
    | importer |
    importer := CodeImporter fromString: source.
    importer parseChunks.
    ^ importer codeDeclarations collect: [ :declaration |
        declaration isMethodDeclaration
            ifTrue: [ { 'method-declaration'. declaration behaviorName asString.
                declaration isMeta asString. declaration protocol asString.
                self node: (OCParser parseMethod: declaration contents) } ]
            ifFalse: [
                declaration isDoItDeclaration ifFalse: [ self error: 'Unsupported file-in declaration' ].
                { 'doit'. self node: (OCParser parseExpression: declaration contents) asSequenceNode } ] ]
!
job: job
    | source mode |
    source := job at: 'source'.
    mode := job at: 'mode'.
    mode = 'parse' ifTrue: [ ^ self node: (OCParser parseExpression: source) asSequenceNode ].
    mode = 'parse-method' ifTrue: [ ^ self node: (OCParser parseMethod: source) ].
    mode = 'parse-file' ifTrue: [ ^ self file: source ].
    self error: 'Unsupported oracle mode'
! !

| jobs results |
jobs := STONJSON fromString: (Smalltalk os environment at: 'ST_PARSE_JOBS') asFileReference contents.
results := jobs collect: [ :job |
    [ Dictionary newFrom: { 'tree' -> (STSyntaxOracle arrays: (STSyntaxOracle job: job)) } ]
        on: Error
        do: [ :error | Dictionary newFrom: { 'error' -> error messageText } ] ].
Stdio stdout nextPutAll: (STONJSON toString: results) utf8Encoded; lf.
Smalltalk exitSuccess.
