# FINN's virtual TWAIN data source. Build with scripts/build-virtual-scanner.sh.
TEMPLATE = lib
TARGET = FinnVirtualScanner
CONFIG += plugin warn_on release
QT += widgets
DEFINES += UNIX
INCLUDEPATH += src common include
macx: LIBS += -framework TWAIN -framework CoreFoundation
# Apple's "\p" strings: a length byte first, as TWAIN on macOS expects.
macx: QMAKE_CXXFLAGS += -fpascal-strings

FORMS += src/MainForm.ui src/About.ui src/ProfileName.ui
RESOURCES += src/qtresources.qrc

SOURCES += $$files(common/*.cpp) $$files(src/*.cpp)
HEADERS += $$files(common/*.h) $$files(src/*.h) include/twain.h
