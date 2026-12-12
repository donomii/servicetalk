"Spawn six probes; each reports which OS and worker it runs on.  Then cross-machine calls and a block."
out := Array new.
1 to: 6 do: [i | out add: (WhereAmI new) describe ].
c := Counter new.
c increment; increment; increment.
arr := Array new.
arr add: 10; add: 20; add: 12.
sum := arr inject: 0 into: [acc x | acc + x ].
out add: 'counter=' , c value printString , ' sum=' , sum printString.
out join: '
'
