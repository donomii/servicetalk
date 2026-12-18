"A named human or agent with independent scratch bindings in the shared object pool."
class SessionParticipant [
    | name kind active workspace focus |
    initialize [ name := ''. kind := 'human'. active := true. focus := ''. workspace := coordinator spawn: '__workspace__' ]
    name: label kind: category [ name := label. kind := category. ^ self ]
    name [ ^ name ]
    kind [ ^ kind ]
    active [ ^ active ]
    focus [ ^ focus ]
    focus: target [ focus := target. ^ self ]
    workspace [ ^ workspace ]
    leave [ active := false. workspace := nil. ^ self ]
]
