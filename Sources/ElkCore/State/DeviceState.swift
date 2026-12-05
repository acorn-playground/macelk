#if os(WASI)
import FoundationEssentials
#else
import Foundation
#endif

/// An expansion's or cartridge's state, in a snapshot: one case per kind of
/// device that has any.
public indirect enum DeviceState: Codable, Sendable {
    case none
    case plus1(Plus1.State)
    case plus3(Plus3.State)
    case soundExpansion(SoundExpansion.State)
    case batteryBackedRAM(BatteryBackedRAMCartridge.State)
    case quarterMegRAM(QuarterMegRAMCartridge.State)
    case romBox(ROMBox.State)
    case firstByteJoystick(FirstByteJoystick.State)
    case tube(TubeCartridge.State)
    case discCartridge(DiscCartridge.State)
    case megaGames(MegaGamesCartridge.State)
    case stopPress64(StopPress64Cartridge.State)
    case click(ClickCartridge.State)
    case elkSD(ElkSDCartridge.State)
}
