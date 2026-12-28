/***************************************************************************
 * Copyright (c) 2007 TWAIN Working Group. All rights reserved.
 * BSD license: see ../LICENSE.
 *
 * Modified for FINN: rewritten to use Qt instead of FreeImage.
 ***************************************************************************/

/**
 * @file VirtualScanner.h
 * A scanner that "scans" the same image file every time.
 */
#ifndef FINN_VIRTUAL_SCANNER_H
#define FINN_VIRTUAL_SCANNER_H

#include <QImage>

#include "Common.h"
#include "twain.h"

/** Paper source: automatic document feeder. */
#define VS_PAPERSOURCE_ADF 0
/** Paper source: flatbed. */
#define VS_PAPERSOURCE_FB 1

/** The settings passed between the scanner and the data source. */
struct SScanSettings
{
  WORD  m_nPaperSource; /**< ADF or flatbed */
  bool  m_bDuplex;      /**< ignored for the flatbed */
  WORD  m_nPixelType;   /**< TWPT_BW, TWPT_GRAY or TWPT_RGB */
  int   m_nRight;       /**< frame edges, in output pixels */
  int   m_nBottom;
  int   m_nLeft;
  int   m_nTop;
  float m_fXResolution; /**< output dots per inch */
  float m_fYResolution;
  float m_fGamma;       /**< 1 leaves the image unchanged */
  float m_fContrast;    /**< -1000 to 1000 */
  float m_fBrightness;  /**< -1000 to 1000 */
  float m_fThreshold;   /**< black and white cut-off, 0 to 255 */
};

class CVirtualScanner : public SScanSettings
{
public:
  CVirtualScanner();

  bool resetScanner();

  /**
   * Copy the next rows of the scanned image, top to bottom. Color rows are in
   * BGR order, and rows are not padded.
   */
  bool getScanStrip(BYTE *pTransferBuffer, DWORD dwRead, DWORD &dwReceived);

  void Lock() { m_bReadOnly = true; }
  void Unlock() { m_bReadOnly = false; }

  /** Load the image and apply the settings to it. */
  bool acquireImage();

  SScanSettings getSetting() const;
  void setSetting(SScanSettings settings);

  /** False once the feeder is empty; it is then refilled for next time. */
  bool isFeederLoaded();
  bool getDeviceOnline() const;

  short GetMaxPagesInADF() { return m_nMaxDocCount; }
  void SetMaxPagesInADF(short nVal) { m_nMaxDocCount = nVal; }

private:
  short getDocumentCount() const;
  bool preScanPrep(const QImage &source);

  QByteArray m_Rows;          /**< the prepared image, m_nBytesPerRow per row */
  int        m_nBytesPerRow;  /**< bytes in a row of the whole image */
  int        m_nSourceHeight; /**< rows in the whole image */
  int        m_nScanLine;     /**< next row to transfer */
  bool       m_bReadOnly;
  DWORD      m_nDestBytesPerRow; /**< bytes in a row of the frame */
  DWORD      m_nRowOffset;       /**< first byte of the frame in every row */
  short      m_nDocCount;
  short      m_nMaxDocCount;
  char       m_szSourceImagePath[PATH_MAX];
};

#endif // FINN_VIRTUAL_SCANNER_H
