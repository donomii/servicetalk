"Compare original configuration policy on the independent reference runtime."
| jobs results |
jobs := STONJSON fromString: (Smalltalk os environment at: 'ST_CONFIG_JOBS') asFileReference contents.
results := jobs collect: [ :job |
    [ Dictionary newFrom: { 'value' -> (STClusterConfiguration
        from: (job at: 'document') baseDirectory: (job at: 'base')) } ]
        on: Error do: [ :error | Dictionary newFrom: { 'error' -> error messageText } ] ].
Stdio stdout nextPutAll: (STONJSON toString: results) utf8Encoded; lf.
Smalltalk exitSuccess.
