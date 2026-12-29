"Independent JSON comparison using the existing reference VM's own library."
| jobs results |
jobs := STONJSON fromString: (Smalltalk os environment at: 'ST_JSON_JOBS') asFileReference contents.
results := jobs collect: [ :job |
    [ | value |
      value := (job at: 'mode') = 'parse'
            ifTrue: [ STONJSON fromString: (job at: 'input') ]
            ifFalse: [ OpalCompiler new evaluate: (job at: 'input') ].
      Dictionary newFrom: {
        'value' -> (STONJSON fromString: (STONJSON toString: value)) } ]
        on: Error do: [ :error | Dictionary newFrom: {
            'error' -> error class name asString. 'message' -> error messageText } ] ].
Stdio stdout nextPutAll: (STONJSON toString: results) utf8Encoded; lf.
Smalltalk exitSuccess.
