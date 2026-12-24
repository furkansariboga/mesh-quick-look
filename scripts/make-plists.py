#!/usr/bin/env python3
"""Writes the Info.plist files of the app, its two extensions.

usage: make-plists.py <version> <output directory>

The list of file types is needed in three places, so it is kept here once.
"""
import plistlib
import sys

# Only shown in the About window.
DEVELOPER = 'Furkan "Asil" Sarıboğa'
YEAR = 2026  # of this version

ID = "io.github.furkansariboga.MeshQuickLook"

# Extensions and a name. No other app is known to declare these types. If one
# does, add its identifier to the last list: Quick Look compares them literally,
# and macOS picks one of the declarations. To find the one of a file:
# mdls -name kMDItemContentType <file>
FORMATS = [
    ("vtk", "VTK data file", ["vtk"], []),
    ("vtu", "VTK unstructured grid", ["vtu"], []),
    ("vtp", "VTK surface data", ["vtp"], []),
    ("vts", "VTK structured grid", ["vts"], []),
    ("vtr", "VTK rectilinear grid", ["vtr"], []),
    ("vti", "VTK image data", ["vti"], []),
    ("msh", "Gmsh mesh", ["msh"], []),
    ("inp", "Abaqus input file", ["inp"], []),
]


def own(name):
    return f"io.github.furkansariboga.{name}"


def common(name, identifier, version, kind):
    return {
        "CFBundleDevelopmentRegion": "en",
        "CFBundleDisplayName": "Mesh Quick Look",
        "CFBundleExecutable": name,
        "CFBundleIdentifier": identifier,
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": "Mesh Quick Look",
        "CFBundlePackageType": kind,
        "CFBundleShortVersionString": version,
        "CFBundleSupportedPlatforms": ["MacOSX"],
        "CFBundleVersion": version,
        "LSMinimumSystemVersion": "10.15",
        "NSHumanReadableCopyright": "MIT License.",
    }


def extension(name, version, point, principal, attributes):
    info = common(name, f"{ID}.{name}", version, "XPC!")
    info["NSExtension"] = {
        "NSExtensionPointIdentifier": point,
        "NSExtensionPrincipalClass": principal,
        "NSExtensionAttributes": attributes,
    }
    return info


def main():
    version, output = sys.argv[1:]
    types = [t for key, _, _, others in FORMATS for t in [own(key)] + others]
    app = common("MeshQuickLook", ID, version, "APPL")
    app.update({
        "CFBundleIconFile": "AppIcon",
        "NSHumanReadableCopyright": f"© {YEAR} {DEVELOPER}",
        "LSApplicationCategoryType": "public.app-category.utilities",
        "NSHighResolutionCapable": True,
        "NSPrincipalClass": "NSApplication",
        "NSSupportsAutomaticGraphicsSwitching": True,
        "CFBundleDocumentTypes": [{
            "CFBundleTypeName": "Mesh file",
            "CFBundleTypeRole": "Viewer",
            "LSHandlerRank": "Alternate",  # never becomes the default by itself
            "LSItemContentTypes": types,
        }],
        "UTImportedTypeDeclarations": [{
            "UTTypeIdentifier": own(key),
            "UTTypeDescription": description,
            "UTTypeConformsTo": ["public.data"],
            "UTTypeTagSpecification": {"public.filename-extension": extensions},
        } for key, description, extensions, _ in FORMATS],
    })
    plists = {
        "App": app,
        "Preview": extension("Preview", version, "com.apple.quicklook.preview", "PreviewViewController",
                             {"QLSupportedContentTypes": types, "QLSupportsSearchableItems": False}),
        "Thumbnail": extension("Thumbnail", version, "com.apple.quicklook.thumbnail", "ThumbnailProvider",
                               {"QLSupportedContentTypes": types, "QLThumbnailMinimumDimension": 16}),
    }
    for name, content in plists.items():
        with open(f"{output}/{name}-Info.plist", "wb") as f:
            plistlib.dump(content, f)


main()
