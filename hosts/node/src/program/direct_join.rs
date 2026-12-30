//! JOIN never resolves a door target or exchanges peer door paths.
use crate::door::{
    MachineJoinError as Error, MachineJoinRedeemResult as Reply, MachineLine, OwnKey,
};
use crate::outside::iroh::{MeshWiring, PeerTicket};
use core_machine::{DeviceClass, MachineId};
use host_door_client::machine::{decode_machine_redeem, parse_rpc_result};
use host_iroh_transport::join::Client;

pub(super) fn admit(
    mesh: &mut MeshWiring,
    line: &MachineLine,
    key: &OwnKey,
    device: DeviceClass,
) -> Result<Client, Error> {
    if mesh.options.off {
        return Err(Error::refused("path.join_disabled", "iroh is disabled"));
    }
    let mut ticket = PeerTicket::from_text(line.address().unwrap_or_default())
        .map_err(|_| Error::refused("path.join_ticket", "invalid join ticket"))?;
    if ticket.machine() != line.shown_on() {
        return Err(Error::refused(
            "path.join_ticket",
            "ticket is not the showing machine",
        ));
    }
    let mut client = Client::connect(&ticket, &mesh.options.config, mesh.options.direct_paths)
        .map_err(Error::transport)?;
    let hello = client.exchange(&[], false).map_err(Error::transport)?;
    let challenge: core_people::Challenge = serde_json::from_value(parse_rpc_result(&hello)?)
        .map_err(|_| Error::transport("invalid join challenge"))?;
    if challenge.vault != Some(line.vault()) || challenge.machine != line.shown_on().0 {
        return Err(Error::refused("path.join_target", "wrong vault or inviter"));
    }
    let binding = client.binding().map_err(Error::transport)?;
    let (proof, _) = key
        .prove_machine_join_channel(&challenge, line.offer(), device, Some(&binding))
        .map_err(Error::key)?;
    let bytes = serde_json::to_vec(&proof).map_err(|_| Error::transport("cannot encode proof"))?;
    let reply = client.exchange(&bytes, false).map_err(Error::transport)?;
    if parse_rpc_result(&reply)?.as_bool() != Some(true) {
        return Err(Error::transport("no join admission"));
    }
    // Carry the validated ticket into the regular, separately roster-judged path.
    ticket.relays = match &mesh.options.config.relay {
        host_iroh_transport::RelayChoice::Private(urls) => urls.clone(),
        _ => Vec::new(),
    };
    if !mesh.options.direct_paths {
        ticket.direct.clear();
    }
    mesh.options.keep_peer(ticket);
    Ok(client)
}

pub(super) fn confirm(
    mut client: Client,
    line: &MachineLine,
    key: &OwnKey,
) -> Result<Reply, Error> {
    let bytes = client.exchange(&[], true).map_err(Error::transport)?;
    let reply = decode_machine_redeem(&bytes)?;
    let valid = match &reply {
        Reply::Done {
            machine,
            vault,
            admitted_on,
            peer_door,
            ..
        } => {
            *machine == MachineId::of_key(&key.public())
                && *vault == line.vault()
                && *admitted_on == line.shown_on()
                && peer_door.is_none()
        }
        Reply::Waiting {
            machine,
            vault,
            admitted_on,
            link,
            ..
        } => {
            *machine == MachineId::of_key(&key.public())
                && *vault == line.vault()
                && *admitted_on == line.shown_on()
                && *link == line.link()
        }
    };
    if !valid {
        return Err(Error::transport("inconsistent join reply"));
    }
    Ok(reply)
}
