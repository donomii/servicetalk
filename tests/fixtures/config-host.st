"Execute original configuration policy using Pharo's independent core library.
 These test-only host adapters are not loaded into the Rust implementation."
Object subclass: #STHost
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!

!STHost class methodsFor: 'configuration comparison'!
isBlank: string
    ^ string trimBoth isEmpty
!
resolvePath: path relativeTo: base
    ^ ((base asFileReference resolveString: path) canonicalize) fullName
! !
