"""Build a per-user Windows x64 MSI from the verified portable distribution."""
import argparse
from pathlib import Path
import subprocess
import uuid
import xml.etree.ElementTree as xml

UPGRADE = uuid.UUID('0b187037-f640-40c7-8f93-ac0ac98f76ea')
VERSION = '10.8.6'  # Windows Installer compares only the first three fields.
NAME = 'Lantern XR Public Beta'
EXE = 'LanternXR-PublicBeta.exe'


def ident(kind, path):
    return kind + uuid.uuid5(UPGRADE, path.casefold()).hex


def element(parent, tag, **attrs):
    return xml.SubElement(parent, tag, attrs)


def build(stage, wix, out):
    if out.exists():
        raise ValueError('Choose a new installer output folder')
    out.mkdir(parents=True)
    icon = Path(__file__).resolve().parents[1] / 'assets/lantern-xr/identity/Lantern-XR.ico'
    for f in [EXE, 'LanternReport.exe', 'LICENSE', 'Getting-Started.html', 'Dependency-Notices.zip',
              'MSVCP140.dll', 'VCRUNTIME140.dll', 'VCRUNTIME140_1.dll']:
        if not (stage / f).is_file():
            raise ValueError(f)
    tree = xml.Element('Wix', xmlns='http://schemas.microsoft.com/wix/2006/wi')
    product = element(tree, 'Product', Id='*', Name=NAME, Language='1033', Version=VERSION,
                      Manufacturer='Lantern XR', UpgradeCode=str(UPGRADE))
    element(product, 'Package', InstallerVersion='500', Compressed='yes', InstallScope='perUser',
            InstallPrivileges='limited', Description=NAME)
    element(product, 'MajorUpgrade', DowngradeErrorMessage='A newer version of [ProductName] is installed.')
    element(product, 'MediaTemplate', EmbedCab='yes', CompressionLevel='mszip')
    element(product, 'Icon', Id='Lantern.ico', SourceFile=str(icon))
    element(product, 'Property', Id='ARPPRODUCTICON', Value='Lantern.ico')
    element(product, 'Property', Id='ARPHELPLINK', Value='https://djembe-s-lantern-xr.github.io/Lantern-XR-Viewer/')
    element(product, 'UIRef', Id='WixUI_Minimal')
    # Use the original license text. Embed the RTF in the MSI, with no network access.
    license_text = (stage / 'LICENSE').read_text(encoding='utf-8')
    license_text = license_text.replace('\\', r'\\').replace('{', r'\{').replace('}', r'\}')
    rtf = out / 'license.rtf'
    rtf.write_bytes((r'{\rtf1\ansi\ansicpg1252{\fonttbl{\f0 Segoe UI;}}\f0\fs19 '
                     + license_text.replace('\n', '\\par\n') + '}').encode('cp1252'))
    element(product, 'WixVariable', Id='WixUILicenseRtf', Value=str(rtf))
    target = element(product, 'Directory', Id='TARGETDIR', Name='SourceDir')
    element(target, 'Directory', Id='DesktopFolder')
    local = element(target, 'Directory', Id='LocalAppDataFolder')
    programs = element(local, 'Directory', Id='UserPrograms', Name='Programs')
    home = element(programs, 'Directory', Id='ViewerDir', Name=NAME)
    feature = element(product, 'Feature', Id='Viewer', Title=NAME, Level='1')
    dirs = {'.': home}

    def component(parent, key):
        cid = ident('C', key)
        c = element(parent, 'Component', Id=cid, Win64='yes', Guid=str(uuid.uuid5(UPGRADE, key.casefold())))
        element(c, 'RegistryValue', Root='HKCU', Key=r'Software\LanternXR\PublicBetaInstaller',
                Name=cid, Type='integer', Value='1', KeyPath='yes')
        element(feature, 'ComponentRef', Id=cid)
        return c

    for path in sorted(stage.rglob('*')):
        if path.is_symlink() or path.is_junction() or not path.resolve().is_relative_to(stage):
            raise ValueError('Unexpected linked input')
        rel = path.relative_to(stage).as_posix()
        parent = dirs[path.parent.relative_to(stage).as_posix()]
        if path.is_dir():
            dirs[rel] = element(parent, 'Directory', Id=ident('D', rel), Name=path.name)
            c = component(dirs[rel], 'folder/' + rel)
            element(c, 'RemoveFolder', Id=ident('R', rel), On='uninstall')
        else:
            c = component(parent, 'file/' + rel)
            element(c, 'File', Id='ViewerExe' if rel == EXE else ident('F', rel),
                    Source=str(path), Name=path.name, Checksum='yes' if rel == EXE else 'no')
            if rel == EXE:
                element(c, 'Shortcut', Id='LaunchLantern', Directory='DesktopFolder', Name=NAME,
                        Target='[#ViewerExe]', Arguments='--vr-ready', WorkingDirectory='ViewerDir', Icon='Lantern.ico')
                element(c, 'RemoveFolder', Id='RemoveViewer', On='uninstall')
                element(c, 'RemoveFolder', Id='RemovePrograms', Directory='UserPrograms', On='uninstall')
    xml.ElementTree(tree).write(out / 'Viewer.wxs', encoding='UTF-8', xml_declaration=True)
    subprocess.run([wix / 'candle.exe', '-nologo', '-arch', 'x64', 'Viewer.wxs'], cwd=out, check=True)
    subprocess.run([wix / 'light.exe', '-nologo', '-ext', str(wix / 'WixUIExtension.dll'), '-spdb',
                    '-out', 'Lantern-XR-Setup-x64.msi', 'Viewer.wixobj'], cwd=out, check=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ('stage', 'wix', 'out'):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    build(args.stage.resolve(), args.wix.resolve(), args.out.resolve())
