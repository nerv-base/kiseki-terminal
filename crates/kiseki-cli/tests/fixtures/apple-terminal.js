// This fixture uses explicit file IO and AppKit only. It never opens a preference domain or Terminal.
ObjC.import('AppKit')

function run([path, action]) {
    if (action === 'seed') {
        const doc = $({
            'Default Window Settings': 'Personal', 'Startup Window Settings': 'Build SSH',
            'Window Settings': {Personal: {name: 'Personal', CommandString: 'echo personal', BackgroundColor: 'original'},
                'Build SSH': {name: 'Build SSH', CommandString: 'ssh build', CursorBlink: true}},
            tabs: ['Personal', 'Build SSH']
        })
        if (!doc.writeToFileAtomically(path, true)) throw Error('fixture seed failed')
        return 'null'
    }
    const doc = $.NSMutableDictionary.alloc.initWithContentsOfFile(path)
    const profiles = doc.objectForKey('Window Settings').mutableCopy
    const personal = profiles.objectForKey('Personal').mutableCopy
    const build = profiles.objectForKey('Build SSH').mutableCopy
    if (action === 'edit' || action === 'switch' || action.startsWith('#')) {
        if (action !== 'switch') {
            const hex = action === 'edit' ? '#0000ff' : action
            const channels = [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16) / 255)
            const data = $.NSKeyedArchiver.archivedDataWithRootObjectRequiringSecureCodingError(
                $.NSColor.colorWithSRGBRedGreenBlueAlpha(...channels, 1), true, null)
            personal.setObjectForKey(data, 'TextColor')
            personal.setObjectForKey($('echo changed later'), 'CommandString')
            profiles.setObjectForKey(personal, 'Personal')
            doc.setObjectForKey(profiles, 'Window Settings')
        } else doc.setObjectForKey($('Build SSH'), 'Default Window Settings')
        if (!doc.writeToFileAtomically(path, true)) throw Error('fixture edit failed')
        return 'null'
    }
    function rgb(data) {
        if (data.isNil()) return null
        if (!data.isKindOfClass($.NSData)) return ObjC.unwrap(data)
        const color = $.NSKeyedUnarchiver.unarchivedObjectOfClassFromDataError($.NSColor, data, null)
            .colorUsingColorSpace($.NSColorSpace.sRGBColorSpace)
        return '#' + [color.redComponent, color.greenComponent, color.blueComponent]
            .map(c => Math.round(c * 255).toString(16).padStart(2, '0')).join('')
    }
    const names = ['Black', 'Red', 'Green', 'Yellow', 'Blue', 'Magenta', 'Cyan', 'White']
    const ansi = names.concat(names.map(n => 'Bright' + n)).map(n => rgb(personal.objectForKey('ANSI' + n + 'Color')))
    const fontData = personal.objectForKey('Font')
    const font = fontData.isNil() ? null : $.NSKeyedUnarchiver.unarchivedObjectOfClassFromDataError($.NSFont, fontData, null)
    return JSON.stringify({ansi, background: rgb(personal.objectForKey('BackgroundColor')), text: rgb(personal.objectForKey('TextColor')),
        command: ObjC.unwrap(personal.objectForKey('CommandString')), keys: ObjC.deepUnwrap(personal.allKeys).sort(),
        size: font && font.pointSize, buildKeys: ObjC.deepUnwrap(build.allKeys).sort(),
        buildCommand: ObjC.unwrap(build.objectForKey('CommandString')), selected: ObjC.unwrap(doc.objectForKey('Default Window Settings')),
        startup: ObjC.unwrap(doc.objectForKey('Startup Window Settings')), tabs: ObjC.deepUnwrap(doc.objectForKey('tabs'))})
}
