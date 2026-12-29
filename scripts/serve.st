| environment role port receiver selectors service |
environment := Smalltalk os environment.
role := environment at: 'ST_ROLE' ifAbsent: [ 'counter' ].
port := (environment at: 'ST_PORT' ifAbsent: [ '19081' ]) asInteger.
(port between: 1024 and: 65535) ifFalse: [ self error: 'Port must be 1024..65535' ].
role caseOf: {
    [ 'counter' ] -> [ receiver := STCounter new. selectors := #(value add:) ].
    [ 'facade' ] -> [
        receiver := STCounterFacade at:
            (environment at: 'ST_PEER' ifAbsent: [ 'http://127.0.0.1:19081' ]).
        selectors := #(value addTwice:) ].
    [ 'inventory' ] -> [
        receiver := STInventory new.
        environment at: 'ST_DATA_DIR' ifPresent: [ :directory | receiver restoreFrom: directory ].
        selectors := #(catalog reserve:quantity:withId: reservation:) ].
    [ 'orders' ] -> [
        receiver := STOrders at:
            (environment at: 'ST_PEER' ifAbsent: [ 'http://127.0.0.1:19181' ]).
        environment at: 'ST_DATA_DIR' ifPresent: [ :directory | receiver restoreFrom: directory ].
        selectors := #(catalog place:quantity:withId: order: pendingOrders recover:) ]
} otherwise: [ self error: 'Role must be counter, facade, inventory or orders' ].
service := STService on: receiver exports: selectors port: port.
Stdio stdout nextPutAll: role , ' listening on http://127.0.0.1:' , port asString; lf; flush.
[ Semaphore new wait ] ensure: [ service stop ].
