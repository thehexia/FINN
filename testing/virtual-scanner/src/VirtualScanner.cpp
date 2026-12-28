/***************************************************************************
 * Copyright (c) 2007 TWAIN Working Group. All rights reserved.
 * BSD license: see ../LICENSE.
 *
 * Modified for FINN: rewritten to use Qt instead of FreeImage.
 ***************************************************************************/

#include "VirtualScanner.h"

#include <QString>
#include <QtMath>

#include <cstdlib>
#include <ctime>
#include <iostream>

#ifdef TWNDS_OS_APPLE
  #include <CoreFoundation/CoreFoundation.h>
#endif

#ifdef TWNDS_OS_LINUX
  #define kTWAIN_DS_DIR "/usr/local/lib/twain/finn-virtual"
#endif

#ifdef TWH_CMP_MSC
extern HINSTANCE g_hinstance;
#endif

// Set this to simulate the number of pages in the feeder.
#define kGETENV_XFERCOUNT "CAP_XFERCOUNT"

// Must match CFBundleIdentifier in Info.plist.
#define kBUNDLE_ID "org.finn.virtualscanner"

namespace
{
const double kMETERS_PER_INCH = 0.0254;
// Larger than the biggest frame and resolution the source offers.
const int kMAX_SIDE = 20000;

// Brightness, contrast (both in percent) and gamma, applied in that order.
void adjust(QImage &image, double brightness, double contrast, double gamma)
{
  if (brightness == 0 && contrast == 0 && gamma == 1.0)
  {
    return;
  }
  uchar table[256];
  for (int i = 0; i < 256; ++i)
  {
    double value = qBound(0.0, i * (100.0 + brightness) / 100.0, 255.0);
    value = qBound(0.0, 128.0 + (value - 128.0) * (100.0 + contrast) / 100.0, 255.0);
    if (gamma > 0)
    {
      value = 255.0 * qPow(value / 255.0, 1.0 / gamma);
    }
    table[i] = static_cast<uchar>(qBound(0.0, value + 0.5, 255.0));
  }
  for (int y = 0; y < image.height(); ++y)
  {
    uchar *row = image.scanLine(y);
    for (int x = 0; x < image.width() * 3; ++x)
    {
      row[x] = table[row[x]];
    }
  }
}
} // namespace

//////////////////////////////////////////////////////////////////////////////
CVirtualScanner::CVirtualScanner() :
  m_nBytesPerRow(0),
  m_nSourceHeight(0),
  m_nScanLine(0),
  m_bReadOnly(false),
  m_nDestBytesPerRow(0),
  m_nRowOffset(0),
  m_nDocCount(0),
  m_nMaxDocCount(0)
{
  memset(m_szSourceImagePath, 0, sizeof(m_szSourceImagePath));

#ifdef TWH_CMP_MSC
  char szDir[PATH_MAX];
  GetModuleFileName(g_hinstance, szDir, PATH_MAX);
  // strip the file name from the path
  for (size_t x = strlen(szDir); x > 0; --x)
  {
    if (PATH_SEPERATOR == szDir[x - 1])
    {
      szDir[x - 1] = 0;
      break;
    }
  }
  SSNPRINTF(m_szSourceImagePath, sizeof(m_szSourceImagePath), PATH_MAX, "%s%cTWAIN_logo.png", szDir, PATH_SEPERATOR);
#elif defined(TWNDS_OS_APPLE)
  CFBundleRef bundle = CFBundleGetBundleWithIdentifier(CFSTR(kBUNDLE_ID));
  CFURLRef url = bundle ? CFBundleCopyResourceURL(bundle, CFSTR("TWAIN_logo"), CFSTR("png"), NULL) : NULL;
  if (url)
  {
    if (!CFURLGetFileSystemRepresentation(url, true, reinterpret_cast<UInt8 *>(m_szSourceImagePath), PATH_MAX))
    {
      m_szSourceImagePath[0] = 0;
    }
    CFRelease(url);
  }
#else
  SSNPRINTF(m_szSourceImagePath, sizeof(m_szSourceImagePath), PATH_MAX, "%s%cTWAIN_logo.png", kTWAIN_DS_DIR, PATH_SEPERATOR);
#endif

  resetScanner();
}

//////////////////////////////////////////////////////////////////////////////
bool CVirtualScanner::resetScanner()
{
  Unlock();

  m_Rows.clear();
  m_nBytesPerRow     = 0;
  m_nSourceHeight    = 0;
  m_nScanLine        = 0;
  m_nDestBytesPerRow = 0;
  m_nRowOffset       = 0;

  m_nDocCount = m_nMaxDocCount = getDocumentCount(); // reload the paper
  m_nPixelType   = TWPT_RGB;
  m_nPaperSource = VS_PAPERSOURCE_ADF;
  m_bDuplex      = false;
  m_nRight       = 0;
  m_nBottom      = 0;
  m_nLeft        = 0;
  m_nTop         = 0;
  m_fXResolution = 200.0;
  m_fYResolution = 200.0;
  m_fGamma       = 1.0;
  m_fContrast    = 0.0;
  m_fBrightness  = 0.0;
  m_fThreshold   = 128.0;

  return true;
}

//////////////////////////////////////////////////////////////////////////////
SScanSettings CVirtualScanner::getSetting() const
{
  return static_cast<SScanSettings>(*this);
}

//////////////////////////////////////////////////////////////////////////////
void CVirtualScanner::setSetting(SScanSettings settings)
{
  static_cast<SScanSettings &>(*this) = settings;
  m_nDocCount = (m_nPaperSource == VS_PAPERSOURCE_ADF) ? m_nMaxDocCount : 1;
}

//////////////////////////////////////////////////////////////////////////////
bool CVirtualScanner::acquireImage()
{
  const QImage source(QString::fromUtf8(m_szSourceImagePath));
  if (source.isNull())
  {
    std::cerr << "ds: could not load the image: " << m_szSourceImagePath << std::endl;
    return false;
  }

  // The page has been taken from the simulated tray.
  m_nDocCount--;

  return preScanPrep(source);
}

//////////////////////////////////////////////////////////////////////////////
bool CVirtualScanner::preScanPrep(const QImage &source)
{
  // The size of the page in inches follows from the file's resolution.
  const double sourceXDpi = source.dotsPerMeterX() * kMETERS_PER_INCH;
  const double sourceYDpi = source.dotsPerMeterY() * kMETERS_PER_INCH;
  if (sourceXDpi < 1 || sourceYDpi < 1)
  {
    return false;
  }
  const int width  = qRound(source.width() / sourceXDpi * m_fXResolution);
  const int height = qRound(source.height() / sourceYDpi * m_fYResolution);
  if (width < 1 || height < 1 || width > kMAX_SIDE || height > kMAX_SIDE)
  {
    return false;
  }

  QImage image = source.convertToFormat(QImage::Format_BGR888)
                   .scaled(width, height, Qt::IgnoreAspectRatio, Qt::SmoothTransformation)
                   .convertToFormat(QImage::Format_BGR888);
  if (image.isNull())
  {
    return false;
  }

  if (m_nPixelType != TWPT_BW)
  {
    adjust(image, m_fBrightness / 10, m_fContrast / 10, m_fGamma);
  }

  int bitsPerPixel = 24;
  if (m_nPixelType == TWPT_GRAY || m_nPixelType == TWPT_BW)
  {
    bitsPerPixel = (m_nPixelType == TWPT_GRAY) ? 8 : 1;
    image = image.convertToFormat(QImage::Format_Grayscale8);
    if (image.isNull())
    {
      return false;
    }
  }

  // Store the rows without Qt's padding.
  m_nBytesPerRow  = BYTES_PERLINE(width, bitsPerPixel);
  m_nSourceHeight = height;
  m_Rows.fill(0, static_cast<qsizetype>(m_nBytesPerRow) * height);
  for (int y = 0; y < height; ++y)
  {
    const uchar *from = image.constScanLine(y);
    char *to = m_Rows.data() + static_cast<qsizetype>(m_nBytesPerRow) * y;
    if (bitsPerPixel == 1)
    {
      // One bit per pixel, leftmost in the high bit, set for white.
      for (int x = 0; x < width; ++x)
      {
        if (from[x] >= m_fThreshold)
        {
          to[x / 8] |= static_cast<char>(0x80 >> (x % 8));
        }
      }
    }
    else
    {
      memcpy(to, from, m_nBytesPerRow);
    }
  }

  if (m_nRight <= 0 || m_nBottom <= 0)
  {
    m_nLeft   = 0;
    m_nTop    = 0;
    m_nRight  = width;
    m_nBottom = height;
  }

  m_nDestBytesPerRow = BYTES_PERLINE(m_nRight - m_nLeft, bitsPerPixel);
  m_nRowOffset       = BYTES_PERLINE(m_nLeft, bitsPerPixel);
  m_nScanLine        = m_nTop;

  return true;
}

//////////////////////////////////////////////////////////////////////////////
// Parts of the frame that lie beyond the page are transferred as zeros.
bool CVirtualScanner::getScanStrip(BYTE *pTransferBuffer, DWORD dwRead, DWORD &dwReceived)
{
  dwReceived = 0;

  if (NULL == pTransferBuffer || 0 == m_nDestBytesPerRow || dwRead < m_nDestBytesPerRow)
  {
    return false;
  }

  const DWORD nMaxRows = dwRead / m_nDestBytesPerRow;
  const DWORD nBytesPerRow = static_cast<DWORD>(m_nBytesPerRow);
  const DWORD nAvailable = m_nRowOffset < nBytesPerRow ? nBytesPerRow - m_nRowOffset : 0;
  const DWORD nCopy = MIN(m_nDestBytesPerRow, nAvailable);

  for (DWORD nRow = 0; nRow < nMaxRows && m_nScanLine < m_nBottom; ++nRow)
  {
    memset(pTransferBuffer, 0, m_nDestBytesPerRow);
    if (m_nScanLine >= 0 && m_nScanLine < m_nSourceHeight && nCopy > 0)
    {
      const char *from = m_Rows.constData() + static_cast<qsizetype>(m_nBytesPerRow) * m_nScanLine;
      memcpy(pTransferBuffer, from + m_nRowOffset, nCopy);
    }
    pTransferBuffer += m_nDestBytesPerRow;
    dwReceived += m_nDestBytesPerRow;
    m_nScanLine++;
  }

  return true;
}

//////////////////////////////////////////////////////////////////////////////
short CVirtualScanner::getDocumentCount() const
{
  // The number of pages in the feeder: CAP_XFERCOUNT if set, else 2. A value
  // of zero or less gives a random number of pages.
  int nCount = 2;

  const char *count = std::getenv(kGETENV_XFERCOUNT);
  if (count)
  {
    nCount = std::atoi(count);
    if (nCount <= 0)
    {
      std::srand(static_cast<unsigned>(std::time(0)));
      nCount = std::rand() % 15;
    }
  }

  return static_cast<short>(nCount);
}

//////////////////////////////////////////////////////////////////////////////
bool CVirtualScanner::isFeederLoaded()
{
  if (m_nDocCount <= 0)
  {
    m_nDocCount = m_nMaxDocCount; // reload the paper
    return false;
  }
  return true;
}

//////////////////////////////////////////////////////////////////////////////
bool CVirtualScanner::getDeviceOnline() const
{
  return true;
}
