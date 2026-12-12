package com.crustyfin.mobile

object CoreBridge {
    init {
        System.loadLibrary("crustyfin")
    }

    external fun call(requestJson: String): String
}
