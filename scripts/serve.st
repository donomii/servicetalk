| environment role port receiver selectors service peer |
environment := Smalltalk os environment.
role := environment at: 'ST_ROLE' ifAbsent: [ 'counter' ].
port := (environment at: 'ST_PORT' ifAbsent: [ '19081' ]) asInteger.
(port between: 1024 and: 65535) ifFalse: [ self error: 'Port must be 1024..65535' ].
role caseOf: {
    [ 'counter' ] -> [ receiver := STCounter new. selectors := #(value add:) ].
    [ 'facade' ] -> [
        peer := environment at: 'ST_PEER' ifAbsent: [ 'http://127.0.0.1:19081' ].
        receiver := STCounterFacade at: peer.
        selectors := #(value addTwice:) ].
    [ 'inventory' ] -> [
        receiver := STInventory new.
        environment at: 'ST_DATA_DIR' ifPresent: [ :directory | receiver restoreFrom: directory ].
        selectors := #(catalog reserve:quantity:withId: reservation:) ].
    [ 'orders' ] -> [
        peer := environment at: 'ST_PEER' ifAbsent: [ 'http://127.0.0.1:19181' ].
        receiver := STOrders at: peer.
        environment at: 'ST_DATA_DIR' ifPresent: [ :directory | receiver restoreFrom: directory ].
        selectors := #(catalog place:quantity:withId: order: pendingOrders recover:) ]
} otherwise: [ self error: 'Role must be counter, facade, inventory or orders' ].
service := STService new
    receiver: receiver exports: selectors;
    identifyAs: (environment at: 'ST_NAME' ifAbsent: [ role ]) role: role dependency: peer;
    startOn: port;
    yourself.
Stdio stdout nextPutAll: role , ' listening on http://127.0.0.1:' , port asString; lf; flush.
[ Semaphore new wait ] ensure: [ service stop ].
