"Original inventory messages and journal-shaped data, serialized by smalltalk-rs."
| inventory message receipt restored |
inventory := STInventory new.
message := STONJSON fromString:
    '{"selector":"reserve:quantity:withId:","arguments":["notebook",2,"json-1"]}'.
receipt := inventory perform: (message at: 'selector') asSymbol
    withArguments: (message at: 'arguments').
restored := STONJSON fromString: (STONJSON toString: receipt).
Dictionary newFrom: {
    'result' -> restored.
    'catalog' -> inventory catalog.
    'journal' -> (Dictionary newFrom: { 'version' -> 1. 'reservation' -> restored copy }) }
