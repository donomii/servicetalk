| orders confirmed rejected |
orders := STRemoteObject at:
    (Smalltalk os environment at: 'ST_URL' ifAbsent: [ 'http://127.0.0.1:19182' ]).
confirmed := orders place: 'notebook' quantity: 2 withId: 'demo-order'.
rejected := orders place: 'pen' quantity: 100 withId: 'demo-out-of-stock'.
(confirmed at: 'status') = 'confirmed' ifFalse: [ self error: 'Expected a confirmed order' ].
((rejected at: 'status') = 'rejected' and: [ (rejected at: 'reason') = 'outOfStock' ])
    ifFalse: [ self error: 'Expected an out-of-stock rejection' ].
(orders order: 'demo-order') = confirmed ifFalse: [ self error: 'Order lookup differs' ].
(orders order: 'demo-out-of-stock') = rejected ifFalse: [ self error: 'Rejected order lookup differs' ].
(orders place: 'notebook' quantity: 2 withId: 'demo-order') = confirmed
    ifFalse: [ self error: 'Repeated order differs' ].
Stdio stdout
    nextPutAll: (STONJSON toString: (Dictionary newFrom: {
        'confirmed' -> confirmed. 'rejected' -> rejected. 'catalog' -> orders catalog }));
    lf; flush.
