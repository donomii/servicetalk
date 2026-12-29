"Original execution-test objects; no production service depends on these classes."
Object subclass: #STExecutionBase
    instanceVariableNames: 'total cleanup'
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!

STExecutionBase subclass: #STExecutionDerived
    instanceVariableNames: 'extra'
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!

STExecutionDerived subclass: #STExecutionLeaf
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!

ProtoObject subclass: #STExecutionProxy
    instanceVariableNames: ''
    classVariableNames: ''
    package: 'ServiceTalk-Tests'!

!STExecutionBase methodsFor: 'testing'!
initialize
    super initialize.
    total := 0.
    cleanup := 0
!
value
    ^ total
!
add: amount
    total := total + amount.
    ^ total
!
setWithoutReturn: amount
    total := amount
!
makeCounter
    | local |
    local := 0.
    ^ [ :delta | local := local + delta ]
!
makeSlotCounter
    ^ [ :delta | total := total + delta ]
!
escape
    ^ [ ^ 42 ]
!
earlyReturn
    [ [ ^ 17 ] value ] value.
    self error: 'Return failed'
!
cleanupReturn
    [ ^ 23 ] ensure: [ cleanup := cleanup + 1 ]
!
cleanupFailure
    [ self error: 'Expected failure' ] ensure: [ cleanup := cleanup + 1 ]
!
cleanupCount
    ^ cleanup
!
handlerReturn
    [ [ Error signal: 'handled' ] on: Error do: [ :error | ^ 31 ] ]
        ensure: [ cleanup := cleanup + 1 ]
!
protectedReturn
    ^ [ ^ 33 ] on: Error do: [ :error | 0 ]
!
literal
    ^ #(1 'a')
!
recurse
    ^ self recurse
! !

!STExecutionBase class methodsFor: 'testing'!
number
    ^ 5
! !

!STExecutionDerived methodsFor: 'testing'!
initialize
    super initialize.
    extra := 10
!
value
    ^ super value + 1
!
add: amount
    ^ super add: amount * 2
!
extra
    ^ extra
!
= other
    ^ self value = other value
!
hash
    ^ self value
!
makeSuperReader
    ^ [ super value ]
! !

!STExecutionDerived class methodsFor: 'testing'!
number
    ^ super number + 1
! !

!STExecutionProxy methodsFor: 'testing'!
doesNotUnderstand: message
    ^ { message selector. message arguments }
! !
