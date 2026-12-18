"A named bookmark to an external or runtime resource (file, URL, process, or service) for shared sessions."
class ResourceMark [
    | label url kind notes createdBy |
    initialize [ label := ''. url := ''. kind := 'resource'. notes := ''. createdBy := '' ]
    label [ ^ label ]
    label: text [ label := text. ^ self ]
    url [ ^ url ]
    url: target [ url := target. ^ self ]
    kind [ ^ kind ]
    kind: category [ kind := category. ^ self ]
    notes [ ^ notes ]
    notes: text [ notes := text. ^ self ]
    createdBy [ ^ createdBy ]
    createdBy: author [ createdBy := author. ^ self ]
    label: name url: target kind: category [
        label := name.
        url := target.
        kind := category.
        ^ self
    ]
    printString [ ^ label , ' (' , kind , ': ' , url , ')' ]
    inspectorMetadata [ ^ '{"properties":[{"name":"label","getter":"label","setter":"label:","type":"string"},{"name":"url","getter":"url","setter":"url:","type":"string"},{"name":"kind","getter":"kind","setter":"kind:","type":"string"},{"name":"notes","getter":"notes","setter":"notes:","type":"string"},{"name":"createdBy","getter":"createdBy","setter":"createdBy:","type":"string"}]}' ]
]