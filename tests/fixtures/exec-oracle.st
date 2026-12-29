"Execute only the project's trusted comparison snippets in the reference VM."
Object subclass: #STValueOracle
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!

!STValueOracle class methodsFor: 'comparison'!
encode: value
    value isNil ifTrue: [ ^ { 'nil' } ].
    (value == true or: [ value == false ]) ifTrue: [ ^ { 'boolean'. value asString } ].
    value isInteger ifTrue: [ ^ { 'integer'. value asString } ].
    value isFloat ifTrue: [ ^ { 'float-bits'. value asIEEE64BitWord asString } ].
    value isSymbol ifTrue: [ ^ { 'symbol'. value asString } ].
    value isString ifTrue: [ ^ { 'string'. value } ].
    value isCharacter ifTrue: [ ^ { 'character'. value asString } ].
    (value isKindOf: ByteArray) ifTrue: [ ^ { 'bytes'. value asArray collect: [ :byte | byte asString ] } ].
    value isArray ifTrue: [ ^ { 'literal-array'. value collect: [ :each | self encode: each ] } ].
    self error: 'Unsupported oracle result'
! !

| jobs results |
jobs := STONJSON fromString: (Smalltalk os environment at: 'ST_EXEC_JOBS') asFileReference contents.
results := jobs collect: [ :job |
    [ Dictionary newFrom: {
        'value' -> (STValueOracle encode: (OpalCompiler new evaluate: (job at: 'source'))) } ]
        on: Error
        do: [ :error | Dictionary newFrom: { 'error' -> error class name asString } ] ].
Stdio stdout nextPutAll: (STONJSON toString: results) utf8Encoded; lf.
Smalltalk exitSuccess.
