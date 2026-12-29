"Run the unchanged inventory domain without HTTP or persistent journals."
| inventory initial receipt repeat rejected catalog |
inventory := STInventory new.
initial := inventory catalog collect: [ :product |
    { product at: 'sku'. product at: 'available' } ].
receipt := inventory reserve: 'notebook' quantity: 2 withId: 'local-1'.
repeat := inventory reserve: 'notebook' quantity: 2 withId: 'local-1'.
rejected := inventory reserve: 'notebook' quantity: 20 withId: 'local-2'.
catalog := inventory catalog collect: [ :product |
    { product at: 'sku'. product at: 'available' } ].
{ initial. receipt at: 'status'. repeat = receipt.
  rejected at: 'status'. catalog. inventory reservation: 'unknown' }
