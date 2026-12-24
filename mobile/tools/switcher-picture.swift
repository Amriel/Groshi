// Картинка перемикача апок з iPhone (.ktx) → PNG: щоб очима побачити, що iOS
// зберегла на диск. sips такі файли з телефона не читає: малює суцільний рожевий.
// Формат розібрано на файлах iOS 27.2: частини «довжина, тип, дані», в «astc» —
// блоки ASTC 4×4 плитками 32×32 у порядку Мортона, поля доповнено до цілих плиток.
import CoreImage
import Metal

struct Bad: Error { let why: String }

func word(_ d: Data, _ at: Int) -> Int {
    d[d.startIndex + at..<d.startIndex + at + 4].reversed().reduce(0) { $0 << 8 | Int($1) }
}

func spread(_ v: Int) -> Int { (0..<5).reduce(0) { $0 | ((v >> $1) & 1) << (2 * $1) } }

let args = CommandLine.arguments
guard args.count == 3 else { throw Bad(why: "вжиток: snapshot файл.ktx картинка.png") }
let file = try Data(contentsOf: URL(fileURLWithPath: args[1]))
guard file.count > 64, file.prefix(4) == Data("AAPL".utf8) else { throw Bad(why: "інший формат") }
let (width, height) = (word(file, 0x28), word(file, 0x2c))
var at = 8
var blocks = Data()
while at + 8 <= file.count {
    let size = word(file, at)
    if file[at + 4..<at + 8] == Data("astc".utf8) { blocks = Data(file[at + 12..<at + 8 + size]) }
    at += 8 + size
}
let tilesX = (width + 127) / 128, tilesY = (height + 127) / 128
let across = tilesX * 32, down = tilesY * 32
guard blocks.count >= across * down * 16 else { throw Bad(why: "даних менше, ніж треба") }
var rows = Data(count: across * down * 16)
for y in 0..<down {
    for x in 0..<across {
        let from = ((y / 32 * tilesX + x / 32) * 1024 + (spread(x % 32) | spread(y % 32) << 1)) * 16
        let to = (y * across + x) * 16
        rows.replaceSubrange(to..<to + 16, with: blocks[from..<from + 16])
    }
}
let format = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .astc_4x4_ldr, width: width, height: height, mipmapped: false)
format.storageMode = .shared
guard let gpu = MTLCreateSystemDefaultDevice(), let texture = gpu.makeTexture(descriptor: format),
      let color = CGColorSpace(name: CGColorSpace.sRGB) else { throw Bad(why: "немає Metal") }
rows.withUnsafeBytes {
    texture.replace(region: MTLRegionMake2D(0, 0, width, height), mipmapLevel: 0, withBytes: $0.baseAddress!, bytesPerRow: across * 16)
}
guard let image = CIImage(mtlTexture: texture, options: [.colorSpace: color]) else { throw Bad(why: "не картинка") }
try CIContext(mtlDevice: gpu).writePNGRepresentation(
    of: image.oriented(.downMirrored), to: URL(fileURLWithPath: args[2]), format: .RGBA8, colorSpace: color)
