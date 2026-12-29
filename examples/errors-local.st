"Typed errors and pass/cleanup, using the original inventory validation."
| validation trace passed |
validation := [ STInventory new reserve: 'pen' quantity: 0 withId: 'bad' ]
    on: Error do: [ :error | error messageText ].
trace := ''.
passed := [
    [ [ STRemoteError signal: 'Offline' ] ensure: [ trace := trace , 'C' ] ]
        on: STRemoteError do: [ :error | trace := trace , 'I'. error pass ]
] on: Error do: [ :error | trace := trace , 'O'. error messageText ].
{ validation. passed. trace }
