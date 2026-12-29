"Migration test oracle only; never loaded by smalltalk-rs."
| source spans |
source := (Smalltalk os environment at: 'ST_LEX_INPUT') asFileReference contents.
spans := (OCScanner scanTokens: source) collect: [ :token | { token start. token stop } ].
Stdio stdout nextPutAll: (STONJSON toString: spans); lf.
Smalltalk exitSuccess.
