// A place a message shares (docs/telegram.md, 「Reading a room」): what crosses as the context's `place`, and the
// placeholder the line stands under, in the words the bot account's reading uses.

import { mtproto } from "./mtproto";
import { fill, POLICY } from "./policy";

import type { Api } from "telegram";
import type { MessagePlace } from "./service";

/** The place a message's media is, or null for any other media and for a point Telegram left empty. */
export function placeOf(message: Api.Message): MessagePlace | null {
  const { Api } = mtproto();
  const media = message.media;

  if (!(media instanceof Api.MessageMediaGeo || media instanceof Api.MessageMediaGeoLive || media instanceof Api.MessageMediaVenue)) {
    return null;
  }

  if (!(media.geo instanceof Api.GeoPoint)) {
    return null;
  }

  return {
    latitude: media.geo.lat,
    longitude: media.geo.long,
    live: media instanceof Api.MessageMediaGeoLive,
    ...(media instanceof Api.MessageMediaVenue ? { title: media.title, address: media.address } : {}),
  };
}

export function placeMark(place: MessagePlace): string {
  const point = { latitude: String(place.latitude), longitude: String(place.longitude) };

  if (place.title !== undefined) {
    return fill(POLICY.kinds.venue, { ...point, title: place.title, address: place.address ?? "" });
  }

  return fill(POLICY.kinds.location, { ...point, live: place.live ? POLICY.kinds.location_live : "" });
}
