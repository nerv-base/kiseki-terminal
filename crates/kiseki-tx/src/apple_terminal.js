// Trusted JXA bridge for Terminal's NSColor/NSFont archives and preference service.
// The theme, profile names and preference path arrive only as data in argv.
ObjC.import('AppKit')

const ansi = ['Black', 'Red', 'Green', 'Yellow', 'Blue', 'Magenta', 'Cyan', 'White']
const keys = ['BackgroundColor', 'TextColor', 'TextBoldColor', 'CursorColor', 'Font']
for (const prefix of ['', 'Bright']) {
    for (const color of ansi) keys.push('ANSI' + prefix + color + 'Color')
}

function archive(object) {
    return $.NSKeyedArchiver.archivedDataWithRootObjectRequiringSecureCodingError(object, true, null)
}

function encode(value) {
    if (value.isNil()) return null
    const data = $.NSPropertyListSerialization.dataWithPropertyListFormatOptionsError(value, 200, 0, null)
    if (data.isNil()) throw Error('Invalid preference value / 无法读取偏好值')
    return ObjC.unwrap(data.base64EncodedStringWithOptions(0))
}

function decode(encoded) {
    const data = $.NSData.alloc.initWithBase64EncodedStringOptions(encoded, 0)
    const value = $.NSPropertyListSerialization.propertyListWithDataOptionsFormatError(data, 0, null, null)
    if (value.isNil()) throw Error('Invalid stored preference / 备份偏好值无效')
    return value
}

function color(hex) {
    if (!/^#[0-9a-f]{6}$/i.test(hex)) throw Error('Invalid RGB / 无效 RGB')
    const rgb = [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16) / 255)
    return archive($.NSColor.colorWithSRGBRedGreenBlueAlpha(rgb[0], rgb[1], rgb[2], 1))
}

function fontFor(profile, visual) {
    if (!visual.fontFamily && !visual.fontSize) return null
    const data = profile.objectForKey('Font')
    let old = null
    if (!data.isNil() && data.isKindOfClass($.NSData)) {
        const font = $.NSKeyedUnarchiver.unarchivedObjectOfClassFromDataError($.NSFont, data, null)
        if (!font.isNil()) old = font
    }
    const size = visual.fontSize || (old && old.pointSize) || $.NSFont.userFixedPitchFontOfSize(0).pointSize
    let font = visual.fontFamily ? $.NSFont.fontWithNameSize(visual.fontFamily, size) : null
    if (!font || font.isNil()) {
        if (!visual.fontSize) return null
        font = old ? $.NSFontManager.sharedFontManager.convertFontToSize(old, size) : $.NSFont.userFixedPitchFontOfSize(size)
    }
    return archive(font)
}

function inspect(suite, visual) {
    const all = suite.objectForKey('Window Settings')
    let name = ObjC.unwrap(suite.objectForKey('Default Window Settings'))
    if (!name) {
        const initial = $.NSDictionary.dictionaryWithContentsOfFile('/System/Applications/Utilities/Terminal.app/Contents/Resources/Initial Settings/settings.plist')
        if (!initial.isNil()) name = ObjC.unwrap(initial.objectForKey('Default Settings'))
    }
    const profile = name && !all.isNil() && all.isKindOfClass($.NSDictionary) ? all.objectForKey(name) : null
    if (!profile || profile.isNil() || !profile.isKindOfClass($.NSDictionary)) return null
    const fields = {}
    function add(key, value) {
        fields[key] = {before: encode(profile.objectForKey(key)), after: encode(value)}
    }
    add('BackgroundColor', color(visual.background))
    add('TextColor', color(visual.text))
    add('TextBoldColor', color(visual.boldText))
    add('CursorColor', color(visual.cursor))
    visual.ansi.forEach((value, index) => add('ANSI' + (index < 8 ? '' : 'Bright') + ansi[index % 8] + 'Color', color(value)))
    const font = fontFor(profile, visual)
    if (font) add('Font', font)
    return {name, fields}
}

function patch(suite, [name, fields], action) {
    const original = suite.objectForKey('Window Settings')
    if (original.isNil()) return []
    if (!original.isKindOfClass($.NSDictionary)) throw Error('Invalid profile list / 配置列表无效')
    const profile = original.objectForKey(name)
    if (profile.isNil() || !profile.isKindOfClass($.NSDictionary)) return []
    const updated = profile.mutableCopy
    const touched = []
    for (const [key, field] of Object.entries(fields)) {
        if (!keys.includes(key)) throw Error('Unexpected profile field / 无效的配置字段')
        const current = encode(profile.objectForKey(key))
        const expected = action === 'reverse' ? field.after : field.before
        const value = action === 'reverse' ? field.before : field.after
        if (current !== expected || current === value) continue
        touched.push(key)
        if (action === 'check') continue
        if (value === null) updated.removeObjectForKey(key)
        else updated.setObjectForKey(decode(value), key)
    }
    if (touched.length && action !== 'check') {
        const all = original.mutableCopy
        all.setObjectForKey(updated, name)
        suite.setObjectForKey(all, 'Window Settings')
    }
    return touched
}

function run(args) {
    const nativePath = ObjC.unwrap($.NSHomeDirectory()) + '/Library/Preferences/com.apple.Terminal.plist'
    // Foundation canonicalizes even *absolute* alternate Library/Preferences paths to
    // login-user domains. Only the exact login-user path may use NSUserDefaults.
    const native = args[0] === nativePath
    const suite = native ? $.NSUserDefaults.alloc.initWithSuiteName('com.apple.Terminal') :
        $.NSMutableDictionary.alloc.initWithContentsOfFile(args[0])
    if (suite.isNil()) {
        if (!native && $.NSFileManager.defaultManager.fileExistsAtPath(args[0])) {
            throw Error('Invalid preference file / 无法读取现有偏好文件')
        }
        return JSON.stringify(args[1] === 'inspect' ? null : [])
    }
    if (native && !suite.synchronize) throw Error('Cannot read preferences / 无法读取偏好设置')
    const data = JSON.parse(args[2])
    if (args[1] === 'inspect') return JSON.stringify(inspect(suite, data))
    const changed = patch(suite, data, args[1])
    if (changed.length && args[1] !== 'check' && !(native ? suite.synchronize : suite.writeToFileAtomically(args[0], true))) {
        throw Error('Preference sync failed / 无法同步偏好设置')
    }
    return JSON.stringify(changed)
}
